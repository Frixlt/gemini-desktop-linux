package robin

import (
	"bytes"
	"compress/flate"
	"compress/gzip"
	"compress/zlib"
	"context"
	"crypto/rand"
	"crypto/tls"
	"encoding/binary"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/auth"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/mcp"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"github.com/sam/gemini-remote-linux/internal/scotty"
	"github.com/sam/gemini-remote-linux/internal/tools"
	"golang.org/x/net/http2"
	"io"
	"net"
	"net/http"
	"net/url"
	"os"
	"strings"
	"sync"
	"time"
)

func NewClient(cfg *config.Config, authMgr *auth.Manager, executor *tools.Executor, mcpReg *mcp.Registry) *Client {
	proxyFn := config.ProxyFunc()
	tr := newH2Transport(proxyFn)
	sharedHTTPTransport := &http.Transport{
		Proxy:               proxyFn,
		MaxIdleConns:        32,
		MaxIdleConnsPerHost: 8,
		IdleConnTimeout:     90 * time.Second,
	}
	return &Client{
		cfg:      cfg,
		authMgr:  authMgr,
		executor: executor,
		mcpReg:   mcpReg,
		h2Client: &http.Client{Transport: tr},
		httpClient: &http.Client{
			Timeout:   10 * time.Second,
			Transport: sharedHTTPTransport,
		},
		imageClient: &http.Client{
			Timeout:       12 * time.Second,
			Transport:     sharedHTTPTransport,
			CheckRedirect: checkGoogleImageRedirect,
		},
		uploader:  scotty.NewUploader(),
		sessionID: newUUID(),
	}
}

func (c *Client) getHTTPClient() *http.Client {
	if c.httpClient != nil {
		return c.httpClient
	}
	return &http.Client{Timeout: 10 * time.Second}
}

func (c *Client) getImageClient() *http.Client {
	if c.imageClient != nil {
		return c.imageClient
	}
	return &http.Client{
		Timeout:       12 * time.Second,
		CheckRedirect: checkGoogleImageRedirect,
	}
}

func (c *Client) getUploader() *scotty.Uploader {
	if c.uploader != nil {
		return c.uploader
	}
	return scotty.NewUploader()
}

const (
	DefaultHost      = "robinfrontend-pa.googleapis.com"
	BundleID         = "com.google.GeminiMacOS"
	AppVersion       = "1.159.4.1815"
	PathRegister     = "/assistant.mobile.robin.notify.GeminiNotifyService/RegisterDevice"
	PathUnregister   = "/assistant.mobile.robin.notify.GeminiNotifyService/UnregisterDevice"
	PathListDevices  = "/assistant.mobile.robin.notify.GeminiNotifyService/ListDevices"
	PathExecuteTools = "/assistant.mobile.robin.notify.GeminiNotifyService/ExecuteRemoteTools"
	PathPresence     = "/assistant.mobile.robin.RobinService/ReportClientPresence"
)

// ttlCallCache provides a short TTL cache and in-flight call coalescing for a single value.
// A generation counter (gen) prevents stale in-flight responses from repopulating the cache after Invalidate().
type ttlCallCache[T any] struct {
	mu       sync.Mutex
	gen      uint64
	val      T
	hasVal   bool
	cachedAt time.Time
	inFlight *ttlFlight[T]
}

type ttlFlight[T any] struct {
	done chan struct{}
	val  T
	err  error
}

func (tc *ttlCallCache[T]) GetOrDo(ctx context.Context, ttl time.Duration, fn func(context.Context) (T, error)) (T, error) {
	tc.mu.Lock()
	if tc.hasVal && time.Since(tc.cachedAt) < ttl {
		v := tc.val
		tc.mu.Unlock()
		return v, nil
	}
	if fl := tc.inFlight; fl != nil {
		tc.mu.Unlock()
		select {
		case <-fl.done:
			return fl.val, fl.err
		case <-ctx.Done():
			var zero T
			return zero, ctx.Err()
		}
	}
	startGen := tc.gen
	fl := &ttlFlight[T]{done: make(chan struct{})}
	tc.inFlight = fl
	tc.mu.Unlock()

	go func() {
		runCtx, cancel := context.WithTimeout(context.WithoutCancel(ctx), 30*time.Second)
		defer cancel()
		val, err := fn(runCtx)

		tc.mu.Lock()
		if err == nil && tc.gen == startGen {
			tc.val = val
			tc.hasVal = true
			tc.cachedAt = time.Now()
		}
		fl.val = val
		fl.err = err
		if tc.inFlight == fl {
			tc.inFlight = nil
		}
		tc.mu.Unlock()
		close(fl.done)
	}()

	select {
	case <-fl.done:
		return fl.val, fl.err
	case <-ctx.Done():
		var zero T
		return zero, ctx.Err()
	}
}

func (tc *ttlCallCache[T]) Invalidate() {
	tc.mu.Lock()
	tc.gen++
	tc.hasVal = false
	tc.cachedAt = time.Time{}
	tc.inFlight = nil
	tc.mu.Unlock()
}

// Client is a gRPC/HTTP2 client for robinfrontend-pa.googleapis.com.
type Client struct {
	cfg         *config.Config
	authMgr     *auth.Manager
	executor    *tools.Executor
	mcpReg      *mcp.Registry
	h2Client    *http.Client
	httpClient  *http.Client
	imageClient *http.Client
	uploader    *scotty.Uploader
	sessionID   string

	// Stream endpoint, auth, and timing overrides for test injection (zero/empty values use production defaults).
	remoteToolEndpoint      string
	accessTokenFn           func(ctx context.Context) (string, error)
	rolloverInterval        time.Duration
	activeTurnRolloverGrace time.Duration
	gracefulCloseTimeout    time.Duration
	gracefulReconnectDelay  time.Duration
	forcedReconnectDelay    time.Duration
	shortStreamThreshold    time.Duration
	proactiveRetryBaseDelay time.Duration
	unaryRetryDelay         time.Duration

	userStatusCache  ttlCallCache[*proto.UserStatusResult]
	userProfileCache ttlCallCache[*UserProfile]
	devicesCache     ttlCallCache[[]proto.RegisteredDeviceSummary]
}

// proxyFuncFromEnv returns the active proxy resolver (native config proxy when enabled,
// otherwise honoring HTTP_PROXY, HTTPS_PROXY, NO_PROXY, and ALL_PROXY).
func proxyFuncFromEnv() func(*http.Request) (*url.URL, error) {
	return config.ProxyFunc()
}

func newH2Transport(proxyFn func(*http.Request) (*url.URL, error)) *http.Transport {
	tr := &http.Transport{
		Proxy: proxyFn,
		DialContext: (&net.Dialer{
			Timeout:   20 * time.Second,
			KeepAlive: 30 * time.Second,
		}).DialContext,
		TLSClientConfig: &tls.Config{
			NextProtos: []string{"h2"},
			MinVersion: tls.VersionTLS12,
		},
		ForceAttemptHTTP2:   true,
		MaxIdleConns:        16,
		MaxIdleConnsPerHost: 8,
		IdleConnTimeout:     60 * time.Second,
		TLSHandshakeTimeout: 25 * time.Second,
	}
	if h2Tr, err := http2.ConfigureTransports(tr); err == nil {
		h2Tr.ReadIdleTimeout = 20 * time.Second
		h2Tr.PingTimeout = 15 * time.Second
	}
	return tr
}

// CloseIdleConnections flushes pooled connections so updated proxy settings take effect immediately.
func (c *Client) CloseIdleConnections() {
	if c == nil {
		return
	}
	if c.h2Client != nil {
		c.h2Client.CloseIdleConnections()
	}
	if c.httpClient != nil {
		c.httpClient.CloseIdleConnections()
	}
	if c.imageClient != nil {
		c.imageClient.CloseIdleConnections()
	}
	if c.uploader != nil {
		c.uploader.CloseIdleConnections()
	}
	if c.authMgr != nil {
		c.authMgr.CloseIdleConnections()
	}
}

func detectAttachmentMimeType(fileName string, data []byte) string {
	return scotty.DetectMimeType(fileName, data)
}

func newUUID() string {
	var b [16]byte
	_, _ = rand.Read(b[:])
	b[6] = (b[6] & 0x0f) | 0x40
	b[8] = (b[8] & 0x3f) | 0x80
	return fmt.Sprintf("%08x-%04x-%04x-%04x-%012x", b[0:4], b[4:6], b[6:8], b[8:10], b[10:16])
}

func (c *Client) locale() string {
	return c.cfg.GetLocale()
}

func (c *Client) grpcErrorPrefix(scope string) string {
	loc := strings.ToLower(c.locale())
	switch {
	case strings.HasPrefix(loc, "ru"):
		return "Ошибка " + scope + "gRPC"
	case strings.HasPrefix(loc, "ko"):
		return scope + "gRPC error"
	default:
		return scope + "gRPC error"
	}
}

func (c *Client) timeZone() string {
	return c.cfg.GetTimeZone()
}

func (c *Client) appVersion() string {
	v := c.cfg.GetAppVersion()
	if strings.TrimSpace(v) == "" {
		return AppVersion
	}
	return v
}

func (c *Client) buildMetadata() []byte {
	return proto.EncodeRequestMetadata(c.locale(), c.timeZone(), c.appVersion(), c.sessionID, strings.ToUpper(c.cfg.DeviceID))
}

func isDebugWireEnabled() bool {
	return os.Getenv("GEMINI_DEBUG_WIRE") == "1"
}

// FrameGRPC prepends the 5-byte gRPC Length-Prefixed-Message header to Protobuf bytes.
func FrameGRPC(payload []byte) []byte {
	frame := make([]byte, 5+len(payload))
	frame[0] = 0 // uncompressed
	binary.BigEndian.PutUint32(frame[1:5], uint32(len(payload)))
	copy(frame[5:], payload)
	return frame
}

const (
	maxGRPCFrameSize         = 64 * 1024 * 1024
	maxHTTPResponseBodyBytes = 32 << 20 // 32 MiB
	maxDrainEOFBytes         = 4 * 1024 * 1024
)

func readLimitedBody(r io.Reader, limit int64) ([]byte, error) {
	if limit <= 0 {
		limit = maxHTTPResponseBodyBytes
	}
	data, err := io.ReadAll(io.LimitReader(r, limit+1))
	if err != nil {
		return data, err
	}
	if int64(len(data)) > limit {
		return data[:limit], fmt.Errorf("HTTP response body exceeds %d bytes", limit)
	}
	return data, nil
}

func readLimitedDecompressed(r io.Reader, limit int) ([]byte, bool, error) {
	if limit <= 0 {
		return nil, true, fmt.Errorf("decompressed gRPC frame exceeds max size (%d bytes)", maxGRPCFrameSize)
	}
	decomp, err := io.ReadAll(io.LimitReader(r, int64(limit)+1))
	if err != nil {
		return decomp, false, err
	}
	if len(decomp) > limit {
		return nil, true, fmt.Errorf("decompressed gRPC frame exceeds max size (%d bytes)", maxGRPCFrameSize)
	}
	return decomp, false, nil
}

func hasGzipHeader(buf []byte) bool {
	return len(buf) >= 2 && buf[0] == 0x1f && buf[1] == 0x8b
}

func hasZlibHeader(buf []byte) bool {
	return len(buf) >= 2 && (buf[0]&0x0f) == 8 && (buf[0]>>4) <= 7 && ((int(buf[0])<<8)+int(buf[1]))%31 == 0
}

// ReadGRPCFrame reads a single gRPC frame from io.Reader and automatically decompresses it when compressed (flag=1).
func ReadGRPCFrame(r io.Reader) ([]byte, error) {
	var hdr [5]byte
	if _, err := io.ReadFull(r, hdr[:]); err != nil {
		return nil, err
	}
	length := binary.BigEndian.Uint32(hdr[1:5])
	if length > maxGRPCFrameSize {
		return nil, fmt.Errorf("gRPC frame length too large: %d", length)
	}
	buf := make([]byte, length)
	if _, err := io.ReadFull(r, buf); err != nil {
		return nil, err
	}
	if hdr[0] == 1 {
		if hasGzipHeader(buf) {
			gr, err := gzip.NewReader(bytes.NewReader(buf))
			if err != nil {
				return nil, fmt.Errorf("failed to decompress gzip gRPC frame (len=%d): %w", len(buf), err)
			}
			defer gr.Close()
			decomp, _, derr := readLimitedDecompressed(gr, maxGRPCFrameSize)
			if derr != nil {
				return nil, derr
			}
			return decomp, nil
		}
		if hasZlibHeader(buf) {
			zr, err := zlib.NewReader(bytes.NewReader(buf))
			if err != nil {
				return nil, fmt.Errorf("failed to decompress zlib gRPC frame (len=%d): %w", len(buf), err)
			}
			defer zr.Close()
			decomp, _, derr := readLimitedDecompressed(zr, maxGRPCFrameSize)
			if derr != nil {
				return nil, derr
			}
			return decomp, nil
		}
		fr := flate.NewReader(bytes.NewReader(buf))
		defer fr.Close()
		decomp, tooLarge, derr := readLimitedDecompressed(fr, maxGRPCFrameSize)
		if derr == nil {
			return decomp, nil
		}
		if tooLarge {
			return nil, derr
		}
		if isDebugWireEnabled() {
			return nil, fmt.Errorf("failed to decompress gRPC frame (len=%d, hex=%x)", len(buf), buf)
		}
		return nil, fmt.Errorf("failed to decompress gRPC frame (len=%d)", len(buf))
	} else if hdr[0] != 0 {
		return nil, fmt.Errorf("unknown gRPC frame compression flag: %d", hdr[0])
	}
	return buf, nil
}

type grpcStatusError struct {
	prefix  string
	status  string
	message string
	rawMsg  string
}

func (e *grpcStatusError) Error() string {
	prefix := e.prefix
	if prefix == "" {
		prefix = "gRPC error"
	}
	if e.message == "" {
		return fmt.Sprintf("%s (status=%s)", prefix, e.status)
	}
	return fmt.Sprintf("%s (status=%s, msg=%s)", prefix, e.status, e.message)
}

func (e *grpcStatusError) isTransient() bool {
	switch e.status {
	case "4", "14": // DEADLINE_EXCEEDED, UNAVAILABLE
		return true
	case "13": // INTERNAL: transient backend dependency RPC timeout/failure
		lower := strings.ToLower(e.rawMsg)
		return strings.Contains(lower, "deadline_exceeded") ||
			strings.Contains(lower, "dependency rpc failed") ||
			strings.Contains(lower, "temporarily unavailable") ||
			strings.Contains(lower, "unavailable")
	default:
		return false
	}
}
