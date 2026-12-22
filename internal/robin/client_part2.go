package robin

import (
	"bytes"
	"context"
	"errors"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"io"
	"net/http"
	"net/url"
	"os"
	"strings"
	"time"
)

func newGRPCStatusError(prefix, grpcStatus, grpcMsg string) *grpcStatusError {
	decoded := grpcMsg
	if unescaped, err := url.PathUnescape(grpcMsg); err == nil {
		decoded = unescaped
	}
	if os.Getenv("GEMINI_DEBUG_WIRE") == "1" && decoded != "" {
		fmt.Fprintf(os.Stderr, "[robin-wire] raw grpc-message (status=%s): %s\n", grpcStatus, decoded)
	}
	return &grpcStatusError{
		prefix:  prefix,
		status:  grpcStatus,
		message: sanitizeGRPCMessage(decoded),
		rawMsg:  decoded,
	}
}

func isTransientGRPCError(err error) bool {
	var gerr *grpcStatusError
	return errors.As(err, &gerr) && gerr.isTransient()
}

func isIdempotentReadRPC(rpcPath string) bool {
	switch rpcPath {
	case PathListConversations,
		PathListConversationTurns,
		PathSearchConversations,
		PathListBots,
		PathGetUserStatus,
		PathGetTermsOfServiceVersion,
		PathListDevices,
		PathListGeminiNotebooks,
		PathListRemySchedules,
		PathListRecommendedSchedules,
		PathListGeminiAppArtifacts,
		PathGetUsageInfo,
		PathListSkills,
		PathCheckGeminiQuota,
		PathListImports:
		return true
	default:
		return false
	}
}

// sanitizeGRPCMessage strips Java stack traces and internal RPC channel debug dumps
// from percent-decoded gRPC error strings, condensing them to a readable single-line summary.
func sanitizeGRPCMessage(decoded string) string {
	s := strings.TrimSpace(strings.ReplaceAll(decoded, "\r\n", "\n"))
	if s == "" {
		return ""
	}
	if strings.Contains(s, "\n") {
		lines := strings.Split(s, "\n")
		var headline, cause string
		for _, rawLine := range lines {
			line := strings.TrimSpace(rawLine)
			if line == "" {
				continue
			}
			if headline == "" {
				headline = trimRPCDebugDetails(simplifyJavaExceptionLine(line))
				continue
			}
			if strings.HasPrefix(line, "Caused by:") {
				c := strings.TrimSpace(strings.TrimPrefix(line, "Caused by:"))
				c = trimRPCDebugDetails(simplifyJavaExceptionLine(c))
				if c != "" {
					cause = c
				}
			}
		}
		if headline != "" {
			if cause != "" && !strings.Contains(headline, cause) {
				s = headline + ": " + cause
			} else {
				s = headline
			}
		}
	} else {
		s = trimRPCDebugDetails(simplifyJavaExceptionLine(s))
	}
	s = strings.Join(strings.Fields(s), " ")
	runes := []rune(s)
	const maxRunes = 220
	if len(runes) > maxRunes {
		s = strings.TrimSpace(string(runes[:maxRunes])) + "…"
	}
	return s
}

func simplifyJavaExceptionLine(line string) string {
	idx := strings.Index(line, ":")
	if idx <= 0 {
		return line
	}
	head := strings.TrimSpace(line[:idx])
	rest := strings.TrimSpace(line[idx+1:])
	if rest == "" {
		return line
	}
	// com.google.assistant.boq...BardStatusException: Dependency RPC failed -> Dependency RPC failed
	if !strings.ContainsAny(head, " \t") && strings.Count(head, ".") >= 2 {
		return rest
	}
	return line
}

func trimRPCDebugDetails(s string) string {
	if !strings.Contains(s, ";") {
		return s
	}
	parts := strings.Split(s, ";")
	kept := make([]string, 0, len(parts))
	for _, rawPart := range parts {
		part := strings.TrimSpace(rawPart)
		if part == "" {
			continue
		}
		// Strip internal Google RpcNetChannel diagnostic fields starting at Channel_..., StartTimeMs=..., ReqID=..., Server=...
		if strings.HasPrefix(part, "Channel_") || strings.Contains(part, "=") || strings.Contains(part, "{") {
			break
		}
		kept = append(kept, part)
	}
	if len(kept) == 0 {
		return strings.TrimSpace(parts[0])
	}
	return strings.Join(kept, "; ")
}

// invokeUnary performs an HTTP/2 gRPC unary call and falls back to OnePlatform HTTP/Protobuf (/$rpc/...) when gRPC is unsupported.
// If the server returns 401 or gRPC UNAUTHENTICATED (16), it force-refreshes the OAuth token and retries once.
// For idempotent read RPCs, if a transient backend error or HTTP/2 transport drop (EOF, client connection lost, etc.) occurs,
// it clears idle connections and retries up to 2 times with a short backoff.
func (c *Client) invokeUnary(ctx context.Context, rpcPath string, reqPayload []byte) ([]byte, error) {
	if _, hasDeadline := ctx.Deadline(); !hasDeadline {
		var cancel context.CancelFunc
		ctx, cancel = context.WithTimeout(ctx, 30*time.Second)
		defer cancel()
	}
	token, err := c.authMgr.AccessToken(ctx)
	if err != nil {
		return nil, err
	}
	body, unauth, err := c.invokeUnaryOnce(ctx, rpcPath, reqPayload, token)
	if err != nil && unauth {
		if refreshed, rerr := c.authMgr.ForceRefresh(ctx); rerr == nil && refreshed != "" {
			token = refreshed
			body, _, err = c.invokeUnaryOnce(ctx, rpcPath, reqPayload, token)
		} else if rerr != nil {
			err = fmt.Errorf("%w (OAuth token refresh failed: %v)", err, rerr)
		}
	}
	if err != nil && isIdempotentReadRPC(rpcPath) {
		const maxRetries = 2
		for attempt := 0; attempt < maxRetries; attempt++ {
			isTransportDrop := isTransientTransportError(err) || IsStreamEOFError(err)
			if !isTransientGRPCError(err) && !isTransportDrop {
				break
			}
			if isTransportDrop && c.h2Client != nil {
				c.h2Client.CloseIdleConnections()
			}
			delay := c.unaryRetryDelay
			if delay == 0 {
				delay = time.Duration(attempt+1) * 300 * time.Millisecond
			} else if delay < 0 {
				delay = 0
			}
			if delay > 0 {
				timer := time.NewTimer(delay)
				select {
				case <-timer.C:
				case <-ctx.Done():
					timer.Stop()
					return nil, err
				}
			} else if ctx.Err() != nil {
				return nil, err
			}
			retryBody, retryUnauth, retryErr := c.invokeUnaryOnce(ctx, rpcPath, reqPayload, token)
			if retryErr == nil {
				return retryBody, nil
			}
			if retryUnauth {
				if refreshed, rerr := c.authMgr.ForceRefresh(ctx); rerr == nil && refreshed != "" {
					token = refreshed
					if retryBody2, _, retryErr2 := c.invokeUnaryOnce(ctx, rpcPath, reqPayload, refreshed); retryErr2 == nil {
						return retryBody2, nil
					} else {
						err = retryErr2
					}
				} else {
					err = retryErr
				}
			} else {
				err = retryErr
			}
		}
	}
	return body, err
}

func shouldFallbackToOnePlatform(statusCode int, contentType string) bool {
	switch statusCode {
	case http.StatusNotFound, http.StatusMethodNotAllowed, http.StatusUnsupportedMediaType, http.StatusNotImplemented:
		return true
	case http.StatusOK:
		return !strings.HasPrefix(strings.ToLower(strings.TrimSpace(contentType)), "application/grpc")
	default:
		return false
	}
}

func (c *Client) invokeUnaryOnce(ctx context.Context, rpcPath string, reqPayload []byte, token string) ([]byte, bool, error) {
	if err := ctx.Err(); err != nil {
		return nil, false, err
	}
	lang := c.locale()

	// First attempt: standard HTTP/2 gRPC framing
	grpcURL := "https://" + DefaultHost + rpcPath
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, grpcURL, bytes.NewReader(FrameGRPC(reqPayload)))
	if err != nil {
		return nil, false, err
	}
	req.Header.Set("Content-Type", "application/grpc")
	req.Header.Set("TE", "trailers")
	req.Header.Set("Authorization", "Bearer "+token)
	req.Header.Set("X-Ios-Bundle-Identifier", BundleID)
	req.Header.Set("Accept-Language", lang)
	req.Header.Set("User-Agent", "grpc-c++/1.62.0 grpc-objc/1.62.0")

	resp, err := c.h2Client.Do(req)
	if err != nil {
		return nil, false, fmt.Errorf("gRPC call failed (%s): %w", rpcPath, err)
	}
	ct := resp.Header.Get("Content-Type")
	if resp.StatusCode == http.StatusUnauthorized {
		_, _ = io.Copy(io.Discard, io.LimitReader(resp.Body, 4096))
		resp.Body.Close()
		return nil, true, fmt.Errorf("gRPC authentication error (HTTP 401)")
	}
	if resp.StatusCode == http.StatusOK && strings.HasPrefix(strings.ToLower(strings.TrimSpace(ct)), "application/grpc") {
		msg, rerr := ReadGRPCFrame(resp.Body)
		// Drain remaining bytes until EOF to ensure HTTP/2 trailers are received.
		_, _ = io.Copy(io.Discard, io.LimitReader(resp.Body, 4096))
		grpcStatus := resp.Trailer.Get("Grpc-Status")
		if grpcStatus == "" {
			grpcStatus = resp.Header.Get("Grpc-Status")
		}
		grpcMsg := resp.Trailer.Get("Grpc-Message")
		if grpcMsg == "" {
			grpcMsg = resp.Header.Get("Grpc-Message")
		}
		resp.Body.Close()
		if rerr == nil && (grpcStatus == "" || grpcStatus == "0") {
			return msg, false, nil
		}
		if grpcStatus != "" && grpcStatus != "0" {
			return nil, grpcStatus == "16", newGRPCStatusError(c.grpcErrorPrefix(""), grpcStatus, grpcMsg)
		}
		return nil, false, fmt.Errorf("gRPC response frame read failed (%s): %w", rpcPath, rerr)
	}

	rawErrBody, _ := io.ReadAll(io.LimitReader(resp.Body, 4096))
	resp.Body.Close()
	if !shouldFallbackToOnePlatform(resp.StatusCode, ct) {
		return nil, false, fmt.Errorf("gRPC call failed (%s, HTTP %d): %s", rpcPath, resp.StatusCode, string(rawErrBody))
	}

	if err := ctx.Err(); err != nil {
		return nil, false, err
	}

	// Second fallback: Google OnePlatform `/$rpc/...` (application/x-protobuf)
	fallbackURL := "https://" + DefaultHost + "/$rpc" + rpcPath
	fbReq, err := http.NewRequestWithContext(ctx, http.MethodPost, fallbackURL, bytes.NewReader(reqPayload))
	if err != nil {
		return nil, false, err
	}
	fbReq.Header.Set("Content-Type", "application/x-protobuf")
	fbReq.Header.Set("Accept", "application/x-protobuf")
	fbReq.Header.Set("Authorization", "Bearer "+token)
	fbReq.Header.Set("X-Ios-Bundle-Identifier", BundleID)
	fbReq.Header.Set("Accept-Language", lang)

	fbResp, err := c.h2Client.Do(fbReq)
	if err != nil {
		return nil, false, fmt.Errorf("gRPC and OnePlatform call failed (%s): %w", rpcPath, err)
	}
	defer fbResp.Body.Close()
	body, rerr := readLimitedBody(fbResp.Body, maxHTTPResponseBodyBytes)
	if rerr != nil {
		return nil, false, fmt.Errorf("RPC %s response read failed (HTTP %d): %w", rpcPath, fbResp.StatusCode, rerr)
	}
	if fbResp.StatusCode == http.StatusUnauthorized {
		return nil, true, fmt.Errorf("RPC %s authentication failed (HTTP 401): %s", rpcPath, string(body))
	}
	if fbResp.StatusCode != http.StatusOK {
		return nil, false, fmt.Errorf("RPC %s failed (HTTP %d): %s", rpcPath, fbResp.StatusCode, string(body))
	}
	return body, false, nil
}

// RegisterDevice registers the current Linux machine along with tool schemas, connected folders, bootstrap files, and MCP servers.
func (c *Client) RegisterDevice(ctx context.Context) (*proto.RegisterDeviceResult, error) {
	bootstrapMap := c.cfg.CollectBootstrapFiles()
	var protoBootstrap []proto.BootstrapFileInfo
	for filename, content := range bootstrapMap {
		protoBootstrap = append(protoBootstrap, proto.BootstrapFileInfo{
			Filename:         filename,
			LastModifiedTime: time.Now().UTC(),
			Content:          string(content),
		})
	}

	var bundledMcp []proto.BundledMcpServerInfo
	if c.mcpReg != nil {
		for _, srv := range c.mcpReg.BundledServers() {
			bundledMcp = append(bundledMcp, proto.BundledMcpServerInfo{
				ServerID: srv.ServerID,
				Enabled:  srv.Enabled,
			})
		}
	}
	if len(bundledMcp) == 0 {
		for _, sc := range c.cfg.CloneMCPServers() {
			bundledMcp = append(bundledMcp, proto.BundledMcpServerInfo{
				ServerID: sc.ServerID,
				Enabled:  sc.Enabled,
			})
		}
	}

	var toolDecls []proto.FunctionDecl
	var skillDecls []proto.SkillDeclarationInfo
	computerUse := false
	if c.executor != nil {
		guard := c.executor.ComputerUse()
		if c.cfg.GetComputerUse().Enabled {
			statusCtx, cancel := context.WithTimeout(ctx, 5*time.Second)
			_, _ = c.GetUserStatus(statusCtx)
			cancel()
		}
		computerUse = guard.Advertise()
		toolDecls = c.executor.Declarations()
		skillDecls = c.executor.CollectSkillDeclarations()
	}

	desktopInfo := proto.EncodeDesktopDeviceInfo(proto.DesktopDeviceParams{
		DeviceID:          strings.ToUpper(c.cfg.DeviceID),
		DeviceName:        c.cfg.DeviceName,
		ToolDeclarations:  toolDecls,
		ConnectedFolders:  c.cfg.CloneConnectedFolders(),
		BootstrapFiles:    protoBootstrap,
		BundledMcp:        bundledMcp,
		SkillDeclarations: skillDecls,
		ComputerUse:       computerUse,
	})

	reqBytes := proto.EncodeRegisterDeviceRequest(c.buildMetadata(), c.appVersion(), desktopInfo)
	respBytes, err := c.invokeUnary(ctx, PathRegister, reqBytes)
	if err != nil {
		return nil, err
	}
	c.devicesCache.Invalidate()
	return proto.DecodeRegisterDeviceResponse(respBytes)
}

// InvalidateDevicesCache immediately invalidates the device list TTL cache.
func (c *Client) InvalidateDevicesCache() {
	c.devicesCache.Invalidate()
}

// UnregisterDevice unregisters the current device.
func (c *Client) UnregisterDevice(ctx context.Context) error {
	return c.UnregisterDeviceByID(ctx, c.cfg.DeviceID)
}

// UnregisterDeviceByID unregisters the remote desktop device with the specified device_id.
func (c *Client) UnregisterDeviceByID(ctx context.Context, deviceID string) error {
	id := strings.TrimSpace(deviceID)
	if id == "" {
		id = c.cfg.DeviceID
	}
	reqBytes := proto.EncodeUnregisterDeviceRequest(c.buildMetadata(), id)
	_, err := c.invokeUnary(ctx, PathUnregister, reqBytes)
	if err == nil {
		c.devicesCache.Invalidate()
	}
	return err
}

// ListDevices retrieves the remote desktop devices registered to the current account (60s TTL cache with in-flight coalescing).
func (c *Client) ListDevices(ctx context.Context) ([]proto.RegisteredDeviceSummary, error) {
	devs, err := c.devicesCache.GetOrDo(ctx, 60*time.Second, func(ctx context.Context) ([]proto.RegisteredDeviceSummary, error) {
		reqBytes := proto.EncodeListDevicesRequest(c.buildMetadata())
		respBytes, err := c.invokeUnary(ctx, PathListDevices, reqBytes)
		if err != nil {
			return nil, err
		}
		return proto.DecodeListDevicesResponse(respBytes)
	})
	if err != nil {
		return nil, err
	}
	out := make([]proto.RegisteredDeviceSummary, len(devs))
	copy(out, devs)
	return out, nil
}

// ReportClientPresence reports the device's online active status.
func (c *Client) ReportClientPresence(ctx context.Context) error {
	reqBytes := proto.EncodeReportClientPresenceRequest(c.buildMetadata(), "")
	_, err := c.invokeUnary(ctx, PathPresence, reqBytes)
	return err
}
