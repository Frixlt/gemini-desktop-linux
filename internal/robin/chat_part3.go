package robin

import (
	"bytes"
	"context"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"
)

// StreamQuery sends a prompt over the ProcessQuery gRPC stream and delivers real-time chunks to callbacks.
func (c *Client) StreamQuery(ctx context.Context, params proto.ChatQueryParams, onChunk func(proto.ChatStreamChunk) error) (*proto.ChatStreamChunk, error) {
	if strings.TrimSpace(params.Text) == "" && len(params.FilePaths) == 0 && len(params.Attachments) == 0 {
		return nil, fmt.Errorf("prompt is empty")
	}
	if params.Locale == "" {
		params.Locale = c.locale()
	}

	token, err := c.authMgr.AccessToken(ctx)
	if err != nil {
		return nil, err
	}

	if len(params.FilePaths) > 0 {
		const (
			maxAttachSize    = 20 << 20 // 20MB
			maxInlineRawSize = 10 << 20 // 10MB: inline via file_raw_contents (field 11, FileSource=9)
		)
		validPaths := make([]string, 0, len(params.FilePaths))
		for _, fp := range params.FilePaths {
			fp = strings.TrimSpace(fp)
			if fp == "" {
				continue
			}
			info, statErr := os.Stat(fp)
			if statErr != nil {
				return nil, fmt.Errorf("failed to inspect attachment (%s): %w", fp, statErr)
			}
			if info.IsDir() {
				return nil, fmt.Errorf("cannot attach directory: %s", fp)
			}
			if info.Size() > maxAttachSize {
				return nil, fmt.Errorf("attachment exceeds 20 MB limit: %s", filepath.Base(fp))
			}
			validPaths = append(validPaths, fp)
		}
		if len(validPaths) > 0 {
			uploaded := make([]proto.ChatAttachment, len(validPaths))
			uploadNames := make([]string, len(validPaths))
			nameCounts := make(map[string]int, len(validPaths))
			for i, fp := range validPaths {
				base := normalizeUploadFilename(filepath.Base(fp))
				nameCounts[base]++
				if nameCounts[base] > 1 {
					ext := filepath.Ext(base)
					stem := strings.TrimSuffix(base, ext)
					base = fmt.Sprintf("%s-%d%s", stem, nameCounts[base], ext)
				}
				uploadNames[i] = base
			}
			upCtx, cancelUp := context.WithCancel(ctx)
			defer cancelUp()

			sem := make(chan struct{}, 4)
			var wg sync.WaitGroup
			var errMu sync.Mutex
			var firstUpErr error

			for idx, fp := range validPaths {
				wg.Add(1)
				go func(i int, path, uploadName string) {
					defer wg.Done()
					select {
					case sem <- struct{}{}:
						defer func() { <-sem }()
					case <-upCtx.Done():
						return
					}
					f, openErr := os.Open(path)
					if openErr != nil {
						errMu.Lock()
						if firstUpErr == nil {
							firstUpErr = fmt.Errorf("failed to read attachment (%s): %w", path, openErr)
							cancelUp()
						}
						errMu.Unlock()
						return
					}
					data, readErr := io.ReadAll(io.LimitReader(f, maxAttachSize+1))
					_ = f.Close()
					if readErr != nil {
						errMu.Lock()
						if firstUpErr == nil {
							firstUpErr = fmt.Errorf("failed to read attachment (%s): %w", path, readErr)
							cancelUp()
						}
						errMu.Unlock()
						return
					}
					if int64(len(data)) > maxAttachSize {
						errMu.Lock()
						if firstUpErr == nil {
							firstUpErr = fmt.Errorf("attachment exceeds 20 MB limit: %s", filepath.Base(path))
							cancelUp()
						}
						errMu.Unlock()
						return
					}
					if len(data) <= maxInlineRawSize {
						uploaded[i] = proto.ChatAttachment{
							MimeType:   detectAttachmentMimeType(uploadName, data),
							FileSource: proto.FileSourceScreenContext,
							Name:       uploadName,
							RawData:    data,
						}
						return
					}
					uploader := c.getUploader()
					blob, upErr := uploader.Upload(upCtx, token, uploadName, "", data, 1)
					if upErr != nil {
						errMu.Lock()
						if firstUpErr == nil {
							firstUpErr = fmt.Errorf("attachment upload failed (%s): %w", filepath.Base(path), upErr)
							cancelUp()
						}
						errMu.Unlock()
						return
					}
					att := proto.ChatAttachment{
						BlobID:     blob.BlobID,
						FileType:   blob.FileType,
						MimeType:   blob.MimeType,
						FileSource: blob.FileSource,
						Name:       blob.Name,
					}
					procRes, procErr := c.ProcessFile(upCtx, att)
					if procRes != nil {
						if procRes.BlobID != "" {
							att.BlobID = procRes.BlobID
						}
						if procRes.CacheKey != "" {
							att.CacheKey = procRes.CacheKey
						}
					}
					if procErr != nil {
						fmt.Fprintf(os.Stderr, "[robin] ProcessFile warning (%s): %v\n", uploadName, procErr)
					}
					uploaded[i] = att
				}(idx, fp, uploadNames[idx])
			}
			wg.Wait()
			if err := ctx.Err(); err != nil {
				return nil, err
			}
			if firstUpErr != nil {
				return nil, firstUpErr
			}
			params.Attachments = append(params.Attachments, uploaded...)
		}
	}

	if params.AgentTask && strings.TrimSpace(params.TargetDeviceID) != "" {
		if (!params.TargetIsLocalSession && params.TargetDeliveryToken == "" && len(params.TargetDesktopInfoRaw) == 0) ||
			(params.TargetIsLocalSession && len(params.TargetDesktopInfoRaw) == 0) {
			if devs, derr := c.ListDevices(ctx); derr == nil {
				wantID := strings.TrimSpace(params.TargetDeviceID)
				for _, dev := range devs {
					if strings.EqualFold(dev.DeviceID, wantID) {
						if params.TargetDeviceName == "" {
							params.TargetDeviceName = dev.DeviceName
						}
						if !params.TargetIsLocalSession {
							params.TargetDeliveryToken = dev.DeliveryToken
						}
						params.TargetDesktopInfoRaw = dev.RawDesktopInfo
						break
					}
				}
			}
		}
		if params.TargetDeviceName == "" && strings.EqualFold(strings.TrimSpace(params.TargetDeviceID), c.cfg.DeviceID) {
			params.TargetDeviceName = c.cfg.DeviceName
		}
	}

	f1, f2, f3 := proto.EncodeProcessQueryFrames(c.buildChatMetadata(), params)
	var rawBody bytes.Buffer
	rawBody.Write(FrameGRPC(f1))
	rawBody.Write(FrameGRPC(f2))
	rawBody.Write(FrameGRPC(f3))
	reqPayload := rawBody.Bytes()

	grpcURL := "https://" + DefaultHost + PathProcessQuery
	doStream := func(tok string) (*http.Response, error) {
		req, err := http.NewRequestWithContext(ctx, http.MethodPost, grpcURL, bytes.NewReader(reqPayload))
		if err != nil {
			return nil, err
		}
		req.Header.Set("Content-Type", "application/grpc")
		req.Header.Set("TE", "trailers")
		req.Header.Set("Authorization", "Bearer "+tok)
		req.Header.Set("X-Ios-Bundle-Identifier", BundleID)
		req.Header.Set("Accept-Language", c.locale())
		req.Header.Set("User-Agent", "grpc-c++/1.62.0 grpc-objc/1.62.0")
		return c.h2Client.Do(req)
	}

	final := &proto.ChatStreamChunk{
		Type:           "done",
		ConversationID: params.ConversationID,
	}
	var prevText, prevThoughts string

	runOnce := func() (receivedAny bool, receivedData bool, runErr error) {
		resp, err := doStream(token)
		if err != nil {
			return false, false, fmt.Errorf("ProcessQuery stream connect failed: %w", err)
		}
		if resp.StatusCode == http.StatusUnauthorized {
			_, _ = io.Copy(io.Discard, io.LimitReader(resp.Body, 4096))
			resp.Body.Close()
			if refreshed, rerr := c.authMgr.ForceRefresh(ctx); rerr == nil && refreshed != "" {
				token = refreshed
				resp, err = doStream(refreshed)
				if err != nil {
					return false, false, fmt.Errorf("ProcessQuery reconnect failed: %w", err)
				}
			} else if rerr != nil {
				return false, false, fmt.Errorf("ProcessQuery authentication failed (HTTP 401; OAuth token refresh failed: %v)", rerr)
			} else {
				return false, false, fmt.Errorf("ProcessQuery authentication failed (HTTP 401)")
			}
		}
		defer resp.Body.Close()

		if resp.StatusCode != http.StatusOK {
			raw, _ := readLimitedBody(resp.Body, maxHTTPResponseBodyBytes)
			return false, false, fmt.Errorf("ProcessQuery HTTP %d: %s", resp.StatusCode, string(raw))
		}

		for {
			frameBytes, err := ReadGRPCFrame(resp.Body)
			if err == io.EOF {
				grpcStatus := resp.Trailer.Get("Grpc-Status")
				if grpcStatus == "" {
					grpcStatus = resp.Header.Get("Grpc-Status")
				}
				grpcMsg := resp.Trailer.Get("Grpc-Message")
				if grpcMsg == "" {
					grpcMsg = resp.Header.Get("Grpc-Message")
				}
				if grpcStatus != "" && grpcStatus != "0" {
					return receivedAny, receivedData, newGRPCStatusError(c.grpcErrorPrefix("ProcessQuery "), grpcStatus, grpcMsg)
				}
				if !receivedAny && grpcStatus == "" {
					return false, false, fmt.Errorf("ProcessQuery stream ended before first frame: %w", io.ErrUnexpectedEOF)
				}
				final.TreeCompleted = true
				return receivedAny, receivedData, nil
			}
			if err != nil {
				return receivedAny, receivedData, fmt.Errorf("ProcessQuery frame read error: %w", err)
			}
			receivedAny = true

			chunks, derr := proto.DecodeProcessQueryResponseFrame(frameBytes)
			if derr != nil {
				continue
			}
			for _, ch := range chunks {
				if ch.ConversationID != "" {
					final.ConversationID = ch.ConversationID
				} else if final.ConversationID != "" {
					ch.ConversationID = final.ConversationID
				}
				if ch.RequestID != "" {
					final.RequestID = ch.RequestID
				} else if final.RequestID != "" {
					ch.RequestID = final.RequestID
				}
				if ch.ResponseID != "" {
					final.ResponseID = ch.ResponseID
				} else if final.ResponseID != "" {
					ch.ResponseID = final.ResponseID
				}
				if ch.Title != "" {
					final.Title = ch.Title
				}
				if ch.ModelAttribution != "" {
					final.ModelAttribution = ch.ModelAttribution
				}
				if ch.ModelDisplayName != "" {
					final.ModelDisplayName = ch.ModelDisplayName
				}
				if ch.MemorySaved {
					final.MemorySaved = true
				}
				if len(ch.SegmentBreaks) > 0 {
					final.SegmentBreaks = ch.SegmentBreaks
				}
				if len(ch.CollapsedBrowsers) > 0 {
					final.CollapsedBrowsers = ch.CollapsedBrowsers
				}
				if ch.BardModeID != "" {
					final.BardModeID = ch.BardModeID
				}
				if ch.TargetDeviceName != "" {
					final.TargetDeviceName = ch.TargetDeviceName
				}
				if ch.StatusText != "" {
					final.StatusText = ch.StatusText
				}
				if len(ch.ToolActivities) > 0 {
					final.ToolActivities = mergeToolActivities(final.ToolActivities, ch.ToolActivities)
				}
				if len(ch.Artifacts) > 0 {
					final.Artifacts = mergeTurnArtifacts(final.Artifacts, ch.Artifacts)
				}
				if len(ch.ModelFiles) > 0 {
					final.ModelFiles = mergeTurnAttachments(final.ModelFiles, ch.ModelFiles)
				}
				if ch.FollowUp != nil {
					final.FollowUp = ch.FollowUp
				}
				if ch.Elicitations != nil {
					final.Elicitations = ch.Elicitations
				}
				if ch.ConfirmationRequest != nil {
					final.ConfirmationRequest = ch.ConfirmationRequest
				}

				if ch.Type == "data" {
					if ch.Text != "" {
						receivedData = true
						if strings.HasPrefix(ch.Text, prevText) {
							ch.Delta = ch.Text[len(prevText):]
						} else if ch.Text != prevText {
							ch.Delta = ch.Text
						}
						prevText = ch.Text
						final.Text = ch.Text
					}
					if ch.Thoughts != "" {
						receivedData = true
						if strings.HasPrefix(ch.Thoughts, prevThoughts) {
							ch.ThoughtsDelta = ch.Thoughts[len(prevThoughts):]
						} else if ch.Thoughts != prevThoughts {
							ch.ThoughtsDelta = ch.Thoughts
						}
						prevThoughts = ch.Thoughts
						final.Thoughts = ch.Thoughts
					}
					if len(ch.Artifacts) > 0 || len(ch.ToolActivities) > 0 || len(ch.ModelFiles) > 0 {
						receivedData = true
					}
					if ch.TreeCompleted {
						final.TreeCompleted = true
					}
					if ch.CompletenessState != 0 {
						final.CompletenessState = ch.CompletenessState
					}
				}
				if ch.Type == "end_of_data" {
					receivedData = true
				}

				if onChunk != nil && (ch.Type == "data" || ch.Type == "identifiers" || ch.Type == "end_of_data") {
					if cbErr := onChunk(ch); cbErr != nil {
						return receivedAny, receivedData, cbErr
					}
				}
			}
		}
	}

	// Safely retry once on idle HTTP/2 disconnect/network reset before the first frame, and up to 3 times
	// on transient PixelPusher UNAVAILABLE errors during attachment processing before any response data arrives.
	const maxAttachAttempts = 4
	for attempt := 0; attempt < maxAttachAttempts; attempt++ {
		receivedAny, receivedData, runErr := runOnce()
		if runErr == nil {
			return final, nil
		}
		if ctx.Err() != nil {
			return final, runErr
		}
		if attempt < 2 && !receivedAny && (IsStreamEOFError(runErr) || isTransientTransportError(runErr)) {
			// Immediately evict the broken idle HTTP/2 socket so the retry establishes a fresh connection (and active proxy).
			if c.h2Client != nil {
				c.h2Client.CloseIdleConnections()
			}
			retryDelay := time.Duration(attempt+1) * 300 * time.Millisecond
			fmt.Printf("[robin] ProcessQuery transient error before first frame (%v) -> retry %d/2 after %v\n", runErr, attempt+1, retryDelay)
			select {
			case <-time.After(retryDelay):
				continue
			case <-ctx.Done():
				return final, ctx.Err()
			}
		}
		if attempt+1 < maxAttachAttempts && !receivedData && len(params.Attachments) > 0 && isTransientDependencyError(runErr) {
			if c.h2Client != nil {
				c.h2Client.CloseIdleConnections()
			}
			retryDelay := time.Duration(500*(1<<attempt)) * time.Millisecond
			fmt.Printf("[robin] ProcessQuery attachment transient error (%v) -> retry %d/%d after %v\n",
				runErr, attempt+1, maxAttachAttempts-1, retryDelay)
			select {
			case <-time.After(retryDelay):
				continue
			case <-ctx.Done():
				return final, ctx.Err()
			}
		}
		return final, runErr
	}
	return final, nil
}

func isTransientDependencyError(err error) bool {
	if err == nil {
		return false
	}
	msg := err.Error()
	return strings.Contains(msg, "PixelPusher") || strings.Contains(msg, "UNAVAILABLE")
}

func isTransientTransportError(err error) bool {
	if err == nil {
		return false
	}
	msg := strings.ToLower(err.Error())
	return strings.Contains(msg, "connection reset by peer") ||
		strings.Contains(msg, "connection reset") ||
		strings.Contains(msg, "broken pipe") ||
		strings.Contains(msg, "client connection lost") ||
		strings.Contains(msg, "http2: server sent goaway") ||
		strings.Contains(msg, "http2: connection closed") ||
		strings.Contains(msg, "tls handshake timeout") ||
		strings.Contains(msg, "unexpected eof") ||
		strings.Contains(msg, "use of closed network connection") ||
		strings.Contains(msg, "connection refused")
}
