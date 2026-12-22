package robin

import (
	"bytes"
	"context"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"io"
	"net/http"
	"strings"
	"time"
)

// ProcessFile invokes RobinService/ProcessFile (server-streaming gRPC) right after
// Scotty upload and drains the stream to EOF so server-side preprocessing
// (e.g. image/PDF cache_key generation) finishes before ProcessQuery.
func (c *Client) ProcessFile(ctx context.Context, att proto.ChatAttachment) (*proto.ProcessFileResult, error) {
	if strings.TrimSpace(att.BlobID) == "" {
		return nil, fmt.Errorf("ProcessFile: empty blob_id")
	}
	pCtx, cancel := context.WithTimeout(ctx, 25*time.Second)
	defer cancel()

	token, err := c.authMgr.AccessToken(pCtx)
	if err != nil {
		return nil, err
	}
	reqBytes := proto.EncodeProcessFileRequest(c.buildChatMetadata(), att)
	framedReq := FrameGRPC(reqBytes)
	grpcURL := "https://" + DefaultHost + PathProcessFile

	doProcessStream := func(tok string) (*proto.ProcessFileResult, bool, error) {
		req, reqErr := http.NewRequestWithContext(pCtx, http.MethodPost, grpcURL, bytes.NewReader(framedReq))
		if reqErr != nil {
			return nil, false, reqErr
		}
		req.Header.Set("Content-Type", "application/grpc")
		req.Header.Set("TE", "trailers")
		req.Header.Set("Authorization", "Bearer "+tok)
		req.Header.Set("X-Ios-Bundle-Identifier", BundleID)
		req.Header.Set("Accept-Language", c.locale())
		req.Header.Set("User-Agent", "grpc-c++/1.62.0 grpc-objc/1.62.0")

		resp, doErr := c.h2Client.Do(req)
		if doErr != nil {
			return nil, false, fmt.Errorf("ProcessFile stream connect failed: %w", doErr)
		}
		defer resp.Body.Close()

		if resp.StatusCode == http.StatusUnauthorized {
			_, _ = io.Copy(io.Discard, io.LimitReader(resp.Body, 4096))
			return nil, true, fmt.Errorf("ProcessFile authentication failed (HTTP 401)")
		}
		if resp.StatusCode != http.StatusOK {
			raw, _ := io.ReadAll(io.LimitReader(resp.Body, 4096))
			return nil, false, fmt.Errorf("ProcessFile HTTP %d: %s", resp.StatusCode, strings.TrimSpace(string(raw)))
		}

		merged := &proto.ProcessFileResult{}
		gotFrame := false
		for {
			frameBytes, rerr := ReadGRPCFrame(resp.Body)
			if rerr == io.EOF {
				grpcStatus := resp.Trailer.Get("Grpc-Status")
				if grpcStatus == "" {
					grpcStatus = resp.Header.Get("Grpc-Status")
				}
				grpcMsg := resp.Trailer.Get("Grpc-Message")
				if grpcMsg == "" {
					grpcMsg = resp.Header.Get("Grpc-Message")
				}
				if grpcStatus != "" && grpcStatus != "0" {
					return merged, grpcStatus == "16", newGRPCStatusError(c.grpcErrorPrefix("ProcessFile "), grpcStatus, grpcMsg)
				}
				if !gotFrame {
					return nil, false, nil
				}
				return merged, false, nil
			}
			if rerr != nil {
				return merged, false, fmt.Errorf("ProcessFile frame read error: %w", rerr)
			}
			gotFrame = true
			if frameRes, derr := proto.DecodeProcessFileResponse(frameBytes); derr == nil && frameRes != nil {
				if frameRes.BlobID != "" {
					merged.BlobID = frameRes.BlobID
				}
				if frameRes.CacheKey != "" {
					merged.CacheKey = frameRes.CacheKey
				}
				if frameRes.ProcessingStatus != proto.FileProcessingStatusUnspecified {
					merged.ProcessingStatus = frameRes.ProcessingStatus
				}
			}
		}
	}

	var lastRes *proto.ProcessFileResult
	var lastErr error
	for attempt := 0; attempt < 2; attempt++ {
		res, unauth, callErr := doProcessStream(token)
		if callErr != nil && unauth {
			if refreshed, rerr := c.authMgr.ForceRefresh(pCtx); rerr == nil && refreshed != "" {
				token = refreshed
				res, _, callErr = doProcessStream(token)
			} else if rerr != nil {
				callErr = fmt.Errorf("%w (OAuth token refresh failed: %v)", callErr, rerr)
			}
		}
		if res != nil {
			lastRes = res
		}
		if callErr == nil {
			return lastRes, nil
		}
		lastErr = callErr
		if attempt == 0 && (IsStreamEOFError(callErr) || isTransientTransportError(callErr) || isTransientGRPCError(callErr)) && pCtx.Err() == nil {
			if c.h2Client != nil {
				c.h2Client.CloseIdleConnections()
			}
			select {
			case <-time.After(300 * time.Millisecond):
				continue
			case <-pCtx.Done():
				return lastRes, pCtx.Err()
			}
		}
		break
	}
	return lastRes, lastErr
}
