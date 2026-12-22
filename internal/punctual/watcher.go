package punctual

import (
	"bytes"
	"context"
	"encoding/base64"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/auth"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"golang.org/x/net/http2"
	"io"
	"math/rand"
	"net"
	"net/http"
	"net/url"
	"strings"
	"sync"
	"sync/atomic"
	"time"
)

func NewWatcher(authMgr *auth.Manager, deviceID string) *Watcher {
	tr := &http.Transport{
		Proxy: config.ProxyFunc(),
		DialContext: (&net.Dialer{
			Timeout:   15 * time.Second,
			KeepAlive: 30 * time.Second,
		}).DialContext,
		ForceAttemptHTTP2:     true,
		MaxIdleConns:          10,
		IdleConnTimeout:       90 * time.Second,
		TLSHandshakeTimeout:   15 * time.Second,
		ResponseHeaderTimeout: 30 * time.Second,
		ExpectContinueTimeout: 1 * time.Second,
	}
	if h2Tr, err := http2.ConfigureTransports(tr); err == nil {
		// Send PING after 30s idle to detect dropped H2 TCP connections.
		h2Tr.ReadIdleTimeout = 30 * time.Second
		h2Tr.PingTimeout = 15 * time.Second
	}
	var tp tokenProvider
	if authMgr != nil {
		tp = authMgr
	}
	return &Watcher{
		authMgr:  tp,
		deviceID: deviceID,
		httpClient: &http.Client{
			Transport: tr,
			Timeout:   0, // Disable timeout for the streaming BackChannel.
		},
		baseURL:         SignalerBaseURL,
		sessionMaxAge:   DefaultSessionMaxAge,
		readTimeout:     DefaultReadWatchdogTimeout,
		punctualTimeout: DefaultPunctualWatchdogTimeout,
	}
}

const (
	SignalerBaseURL = "https://signaler-pa.googleapis.com"
	PunctualProject = "assistant-bard"

	// Signaler MultiWatch subscriptions silently expire server-side after ~20 minutes, so rotate proactively every 12 minutes.
	DefaultSessionMaxAge           = 12 * time.Minute
	DefaultReadWatchdogTimeout     = 90 * time.Second
	DefaultPunctualWatchdogTimeout = 3 * time.Minute
	maxWebChannelChunkBytes        = 16 * 1024 * 1024
)

// Handler is the callback invoked when a WakeUpEvent arrives.
type Handler func(ctx context.Context, ev *proto.WakeUpEvent)

type tokenProvider interface {
	AccessToken(ctx context.Context) (string, error)
	ForceRefresh(ctx context.Context) (string, error)
}

// Watcher subscribes to the Punctual WebChannel V8 stream on signaler-pa.googleapis.com.
type Watcher struct {
	authMgr         tokenProvider
	deviceID        string
	httpClient      *http.Client
	baseURL         string
	sessionMaxAge   time.Duration
	readTimeout     time.Duration
	punctualTimeout time.Duration
	connected       atomic.Bool
	connMu          sync.RWMutex
	onConnChange    func(bool)
}

// SetOnConnectionChange registers a callback notified on Punctual WebChannel connection state changes.
func (w *Watcher) SetOnConnectionChange(fn func(bool)) {
	w.connMu.Lock()
	w.onConnChange = fn
	w.connMu.Unlock()
}

// IsConnected reports whether the Punctual WebChannel stream is currently connected.
func (w *Watcher) IsConnected() bool {
	return w.connected.Load()
}

func (w *Watcher) setConnected(v bool) {
	prev := w.connected.Swap(v)
	if prev == v {
		return
	}
	w.connMu.RLock()
	fn := w.onConnChange
	w.connMu.RUnlock()
	if fn != nil {
		fn(v)
	}
}

func (w *Watcher) effectiveBaseURL() string {
	if w.baseURL != "" {
		return w.baseURL
	}
	return SignalerBaseURL
}

func (w *Watcher) effectiveSessionMaxAge() time.Duration {
	if w.sessionMaxAge > 0 {
		return w.sessionMaxAge
	}
	return DefaultSessionMaxAge
}

func (w *Watcher) effectiveReadTimeout() time.Duration {
	if w.readTimeout > 0 {
		return w.readTimeout
	}
	return DefaultReadWatchdogTimeout
}

func (w *Watcher) effectivePunctualTimeout() time.Duration {
	if w.punctualTimeout > 0 {
		return w.punctualTimeout
	}
	return DefaultPunctualWatchdogTimeout
}

// Run maintains the Punctual WebChannel connection with exponential backoff until the context is canceled.
func (w *Watcher) Run(ctx context.Context, handler Handler) error {
	backoff := 2 * time.Second
	for {
		select {
		case <-ctx.Done():
			return ctx.Err()
		default:
		}

		start := time.Now()
		err := w.watchOnce(ctx, handler)
		if ctx.Err() != nil {
			return ctx.Err()
		}
		if time.Since(start) > 15*time.Second {
			backoff = 2 * time.Second
		}
		if err == nil {
			fmt.Printf("[punctual] Proactive session rotation interval (%v) reached -> opening new WebChannel session immediately\n", w.effectiveSessionMaxAge())
			continue
		}
		fmt.Printf("[punctual] Stream disconnected (%v), reconnecting in %v...\n", err, backoff)
		select {
		case <-ctx.Done():
			return ctx.Err()
		case <-time.After(backoff):
		}
		if backoff < 30*time.Second {
			backoff *= 2
		}
	}
}

func (w *Watcher) chooseServerOnce(ctx context.Context, token string) (string, bool, error) {
	reqCtx, cancel := context.WithTimeout(ctx, 15*time.Second)
	defer cancel()

	reqBytes := proto.EncodeChooseServerRequest(PunctualProject, "bard-client-sync")
	req, err := http.NewRequestWithContext(reqCtx, http.MethodPost, w.effectiveBaseURL()+"/punctual/v1/chooseServer", bytes.NewReader(reqBytes))
	if err != nil {
		return "", false, err
	}
	req.Header.Set("Authorization", "Bearer "+token)
	req.Header.Set("Content-Type", "application/x-protobuf")
	req.Header.Set("Accept", "application/x-protobuf")
	req.Header.Set("X-Goog-Encode-Response-If-Executable", "base64")

	resp, err := w.httpClient.Do(req)
	if err != nil {
		return "", false, err
	}
	defer resp.Body.Close()
	body, _ := io.ReadAll(io.LimitReader(resp.Body, 1<<20))
	if resp.StatusCode == http.StatusUnauthorized {
		return "", true, fmt.Errorf("chooseServer HTTP 401: %s", string(body))
	}
	if resp.StatusCode != http.StatusOK {
		return "", false, fmt.Errorf("chooseServer HTTP %d: %s", resp.StatusCode, string(body))
	}
	if sid, derr := proto.DecodeChooseServerResponse(body); derr == nil {
		return sid, false, nil
	}
	if decoded, berr := base64.StdEncoding.DecodeString(strings.TrimSpace(string(body))); berr == nil {
		sid, derr := proto.DecodeChooseServerResponse(decoded)
		return sid, false, derr
	}
	sid, derr := proto.DecodeChooseServerResponse(body)
	return sid, false, derr
}

func (w *Watcher) chooseServer(ctx context.Context, token string) (string, error) {
	sid, unauth, err := w.chooseServerOnce(ctx, token)
	if err != nil && unauth && w.authMgr != nil {
		if refreshed, rerr := w.authMgr.ForceRefresh(ctx); rerr == nil && refreshed != "" {
			sid, _, err = w.chooseServerOnce(ctx, refreshed)
		}
	}
	return sid, err
}

func (w *Watcher) forwardChannelOnce(ctx context.Context, fwdURL, formBody, token string) ([]byte, bool, error) {
	reqCtx, cancel := context.WithTimeout(ctx, 15*time.Second)
	defer cancel()

	fwdReq, err := http.NewRequestWithContext(reqCtx, http.MethodPost, fwdURL, strings.NewReader(formBody))
	if err != nil {
		return nil, false, err
	}
	fwdReq.Header.Set("Authorization", "Bearer "+token)
	fwdReq.Header.Set("Content-Type", "application/x-www-form-urlencoded")
	fwdReq.Header.Set("X-Client-Protocol", "webchannel")
	fwdReq.Header.Set("X-WebChannel-Content-Type", "application/x-protobuf")

	fwdResp, err := w.httpClient.Do(fwdReq)
	if err != nil {
		return nil, false, fmt.Errorf("ForwardChannel request failed: %w", err)
	}
	fwdBody, _ := io.ReadAll(io.LimitReader(fwdResp.Body, 1<<20))
	fwdResp.Body.Close()
	if fwdResp.StatusCode == http.StatusUnauthorized {
		return nil, true, fmt.Errorf("ForwardChannel HTTP 401: %s", string(fwdBody))
	}
	if fwdResp.StatusCode != http.StatusOK {
		return nil, false, fmt.Errorf("ForwardChannel HTTP %d: %s", fwdResp.StatusCode, string(fwdBody))
	}
	return fwdBody, false, nil
}

// ProbeServer performs a single check that the Punctual chooseServer endpoint responds normally with the current OAuth token.
func (w *Watcher) ProbeServer(ctx context.Context) error {
	token, err := w.authMgr.AccessToken(ctx)
	if err != nil {
		return fmt.Errorf("failed to acquire access token: %w", err)
	}
	sid, err := w.chooseServer(ctx, token)
	if err != nil {
		return err
	}
	if strings.TrimSpace(sid) == "" {
		return fmt.Errorf("chooseServer response returned an empty session ID")
	}
	return nil
}

func (w *Watcher) watchOnce(parentCtx context.Context, handler Handler) error {
	// Signaler MultiWatch subscriptions silently expire after ~20 minutes, so rotate proactively before expiration.
	ctx, cancel := context.WithTimeout(parentCtx, w.effectiveSessionMaxAge())
	defer cancel()

	token, err := w.authMgr.AccessToken(ctx)
	if err != nil {
		return err
	}

	gsessionID, err := w.chooseServer(ctx, token)
	if err != nil {
		return fmt.Errorf("chooseServer failed: %w", err)
	}
	// Re-fetch the latest token because chooseServer may have triggered a 401 refresh internally.
	if freshTok, terr := w.authMgr.AccessToken(ctx); terr == nil && freshTok != "" {
		token = freshTok
	}

	// Step 1: Issue SID via ForwardChannel POST and send MultiWatchRequestBatch.
	rid := 10000 + rand.Intn(80000)
	zx := randomZX()
	batchBytes := proto.EncodeMultiWatchRequestBatch(PunctualProject)
	b64Batch := base64.StdEncoding.EncodeToString(batchBytes)
	formBody := fmt.Sprintf("count=1&ofs=0&req0___data__=%s", url.QueryEscape(b64Batch))

	fwdURL := fmt.Sprintf("%s/punctual/multi-watch/channel?VER=8&gsessionid=%s&RID=%d&CVER=22&zx=%s&t=1",
		w.effectiveBaseURL(), url.QueryEscape(gsessionID), rid, zx)

	fwdBody, fwdUnauth, err := w.forwardChannelOnce(ctx, fwdURL, formBody, token)
	if err != nil && fwdUnauth && w.authMgr != nil {
		if refreshed, rerr := w.authMgr.ForceRefresh(ctx); rerr == nil && refreshed != "" {
			token = refreshed
			fwdBody, _, err = w.forwardChannelOnce(ctx, fwdURL, formBody, token)
		}
	}
	if err != nil {
		return err
	}

	sid := extractSID(string(fwdBody))
	if sid == "" {
		return fmt.Errorf("failed to extract SID from ForwardChannel response: %s", string(fwdBody))
	}
	fmt.Printf("[punctual] WebChannel session connected (gsessionid=%s, SID=%s)\n", gsessionID, sid)
	w.setConnected(true)
	defer w.setConnected(false)

	// Step 2: BackChannel GET streaming loop (preserves last Punctual activity time across BackChannel reconnects).
	var lastPunctualNano atomic.Int64
	lastPunctualNano.Store(time.Now().UnixNano())

	aid := 0
	unauthRetried := false
	for {
		if ctx.Err() != nil {
			if parentCtx.Err() == nil {
				return nil // Planned session rotation.
			}
			return parentCtx.Err()
		}
		token, err = w.authMgr.AccessToken(ctx)
		if err != nil {
			return err
		}

		backURL := fmt.Sprintf("%s/punctual/multi-watch/channel?VER=8&gsessionid=%s&SID=%s&RID=rpc&CI=0&AID=%d&TYPE=xmlhttp&zx=%s&t=1",
			w.effectiveBaseURL(), url.QueryEscape(gsessionID), url.QueryEscape(sid), aid, randomZX())

		backReq, err := http.NewRequestWithContext(ctx, http.MethodGet, backURL, nil)
		if err != nil {
			return err
		}
		backReq.Header.Set("Authorization", "Bearer "+token)
		backReq.Header.Set("X-Client-Protocol", "webchannel")
		backReq.Header.Set("X-WebChannel-Content-Type", "application/x-protobuf")

		backResp, err := w.httpClient.Do(backReq)
		if err != nil {
			if ctx.Err() != nil && parentCtx.Err() == nil {
				return nil
			}
			return fmt.Errorf("BackChannel connection error: %w", err)
		}
		if backResp.StatusCode == http.StatusUnauthorized {
			b, _ := io.ReadAll(io.LimitReader(backResp.Body, 4096))
			backResp.Body.Close()
			if !unauthRetried && w.authMgr != nil {
				if refreshed, rerr := w.authMgr.ForceRefresh(ctx); rerr == nil && refreshed != "" {
					unauthRetried = true
					continue
				}
			}
			return fmt.Errorf("BackChannel HTTP 401: %s", string(b))
		}
		if backResp.StatusCode != http.StatusOK {
			b, _ := io.ReadAll(io.LimitReader(backResp.Body, 4096))
			backResp.Body.Close()
			return fmt.Errorf("BackChannel HTTP %d: %s", backResp.StatusCode, string(b))
		}
		unauthRetried = false

		newAID, streamErr := w.consumeBackChannel(parentCtx, backResp.Body, aid, &lastPunctualNano, handler)
		backResp.Body.Close()
		aid = newAID
		if ctx.Err() != nil && parentCtx.Err() == nil {
			return nil
		}
		if streamErr != nil && streamErr != io.EOF {
			return streamErr
		}
	}
}
