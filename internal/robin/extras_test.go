package robin

import (
	"bytes"
	"context"
	"errors"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/sam/gemini-remote-linux/internal/auth"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
)

func TestIsAllowedGoogleImageHost(t *testing.T) {
	allowed := []string{
		"lh3.googleusercontent.com",
		"LH3.GOOGLEUSERCONTENT.COM",
		"encrypted-tbn0.gstatic.com",
	}
	for _, host := range allowed {
		if !isAllowedGoogleImageHost(host) {
			t.Fatalf("expected allowed host to be accepted: %s", host)
		}
	}

	blocked := []string{
		"example.com",
		"googleusercontent.com.evil.test",
		"evil-gstatic.com",
		"127.0.0.1",
		"localhost",
		"",
	}
	for _, host := range blocked {
		if isAllowedGoogleImageHost(host) {
			t.Fatalf("expected blocked host to be rejected: %s", host)
		}
	}
}

func TestCheckGoogleImageRedirect(t *testing.T) {
	// HTTPS redirect to an allowed host should pass while stripping the Authorization header
	req, err := http.NewRequest(http.MethodGet, "https://lh3.googleusercontent.com/image.png", nil)
	if err != nil {
		t.Fatal(err)
	}
	req.Header.Set("Authorization", "Bearer dummy-token")
	if err := checkGoogleImageRedirect(req, []*http.Request{req}); err != nil {
		t.Fatalf("allowed redirect failed: %v", err)
	}
	if got := req.Header.Get("Authorization"); got != "" {
		t.Fatalf("Authorization header was not stripped on redirect: %q", got)
	}

	// Block redirect to external host
	evilReq, _ := http.NewRequest(http.MethodGet, "https://evil.example.com/steal", nil)
	if err := checkGoogleImageRedirect(evilReq, []*http.Request{req}); err == nil {
		t.Fatalf("external host redirect was not blocked")
	}

	// Block unencrypted HTTP redirect
	httpReq, _ := http.NewRequest(http.MethodGet, "http://lh3.googleusercontent.com/image.png", nil)
	if err := checkGoogleImageRedirect(httpReq, []*http.Request{req}); err == nil {
		t.Fatalf("HTTP redirect was not blocked")
	}

	// Block excessive redirect count
	tooMany := make([]*http.Request, 5)
	if err := checkGoogleImageRedirect(req, tooMany); err == nil {
		t.Fatalf("more than 5 redirects were not blocked")
	}
}

func TestFetchAvatarBytesRejectsUnsafeURLs(t *testing.T) {
	cli := &Client{}
	for _, bad := range []string{
		"",
		"http://lh3.googleusercontent.com/avatar.png",
		"https://evil.example.com/avatar.png",
		"file:///etc/passwd",
	} {
		if _, _, err := cli.FetchAvatarBytes(context.Background(), bad); err == nil {
			t.Fatalf("disallowed avatar URL was accepted: %q", bad)
		}
	}
}

func TestDedupAppArtifacts(t *testing.T) {
	in := []proto.AppArtifact{
		{ID: "a1", ResponseID: "rc1", Kind: "document", ConversationID: "c1", Title: "Dashboard", CreatedAtUnix: 100},
		{ID: "a1", ResponseID: "rc1", Kind: "document", ConversationID: "c1", Title: "Dashboard", CreatedAtUnix: 100},
		{ID: "a2", ResponseID: "rc2", Kind: "document", ConversationID: "c1", Title: "Dashboard", CreatedAtUnix: 100},
		{ID: "i1", Kind: "image", ConversationID: "c2", URL: "https://lh3.googleusercontent.com/x", Title: "img"},
		{ID: "i2", Kind: "image", ConversationID: "c2", URL: "https://lh3.googleusercontent.com/x", Title: "img"},
		{ID: "d2", ResponseID: "rc3", Kind: "document", ConversationID: "c3", Title: "Other Document", CreatedAtUnix: 200},
	}
	got := dedupAppArtifacts(in)
	if len(got) != 3 {
		t.Fatalf("artifact dedup failed: want 3, got %d (%+v)", len(got), got)
	}
}

type roundTripFunc func(*http.Request) (*http.Response, error)

func (f roundTripFunc) RoundTrip(req *http.Request) (*http.Response, error) {
	return f(req)
}

func newTestAuthManager(t *testing.T) *auth.Manager {
	t.Helper()
	t.Setenv("XDG_CONFIG_HOME", t.TempDir())
	m := auth.NewManager()
	if err := m.ImportToken(context.Background(), "ya29.test-token"); err != nil {
		t.Fatalf("failed to initialize test token: %v", err)
	}
	return m
}

func TestTTLCallCacheGenerationPreventsStalePollution(t *testing.T) {
	var cache ttlCallCache[string]
	started := make(chan struct{})
	releaseOld := make(chan struct{})
	var calls atomic.Int32

	oldDone := make(chan string, 1)
	go func() {
		v, err := cache.GetOrDo(context.Background(), time.Minute, func(ctx context.Context) (string, error) {
			calls.Add(1)
			close(started)
			<-releaseOld
			return "stale-value", nil
		})
		if err != nil {
			t.Errorf("old generation call failed: %v", err)
		}
		oldDone <- v
	}()

	<-started
	// Invalidate cache while in-flight
	cache.Invalidate()

	// New generation request must not join the old generation and must fetch the fresh value.
	fresh, err := cache.GetOrDo(context.Background(), time.Minute, func(ctx context.Context) (string, error) {
		calls.Add(1)
		return "fresh-value", nil
	})
	if err != nil || fresh != "fresh-value" {
		t.Fatalf("new generation value mismatch: val=%q err=%v", fresh, err)
	}

	// Late completion of the old generation must not overwrite the cache.
	close(releaseOld)
	if gotOld := <-oldDone; gotOld != "stale-value" {
		t.Fatalf("old generation return value mismatch: %q", gotOld)
	}

	cached, err := cache.GetOrDo(context.Background(), time.Minute, func(ctx context.Context) (string, error) {
		calls.Add(1)
		return "unexpected-refetch", nil
	})
	if err != nil || cached != "fresh-value" {
		t.Fatalf("old generation response polluted cache: got=%q err=%v", cached, err)
	}
	if calls.Load() != 2 {
		t.Fatalf("expected 2 total remote calls, got %d", calls.Load())
	}
}

func TestInvokeUnaryOnceFallbackPolicyAndDefaultDeadline(t *testing.T) {
	cfg := &config.Config{DeviceID: "DEV-1", Locale: "en-US"}
	authMgr := newTestAuthManager(t)

	// 1) Already-canceled context returns immediately without making an HTTP call
	var calls atomic.Int32
	cli := &Client{
		cfg:     cfg,
		authMgr: authMgr,
		h2Client: &http.Client{
			Transport: roundTripFunc(func(req *http.Request) (*http.Response, error) {
				calls.Add(1)
				return nil, errors.New("should not be called")
			}),
		},
	}
	canceledCtx, cancel := context.WithCancel(context.Background())
	cancel()
	if _, _, err := cli.invokeUnaryOnce(canceledCtx, PathListDevices, []byte{1}, "tok"); !errors.Is(err, context.Canceled) {
		t.Fatalf("expected immediate return for canceled context: %v", err)
	}
	if calls.Load() != 0 {
		t.Fatalf("unexpected HTTP call made with canceled context: %d", calls.Load())
	}

	// 2) Disallow /$rpc fallback on HTTP 500 (prevent duplicate execution of non-idempotent RPCs)
	calls.Store(0)
	cli.h2Client.Transport = roundTripFunc(func(req *http.Request) (*http.Response, error) {
		calls.Add(1)
		return &http.Response{
			StatusCode: http.StatusInternalServerError,
			Header:     http.Header{"Content-Type": []string{"text/plain"}},
			Body:       io.NopCloser(bytes.NewReader([]byte("internal error"))),
		}, nil
	})
	if _, _, err := cli.invokeUnaryOnce(context.Background(), PathDeleteConversation, []byte{1}, "tok"); err == nil {
		t.Fatal("expected error on HTTP 500")
	}
	if calls.Load() != 1 {
		t.Fatalf("/$rpc fallback must not run on HTTP 500: calls=%d", calls.Load())
	}

	// 3) Verify /$rpc fallback on HTTP 404 and default 30s deadline applied by invokeUnary
	calls.Store(0)
	var sawDeadline bool
	cli.h2Client.Transport = roundTripFunc(func(req *http.Request) (*http.Response, error) {
		if _, ok := req.Context().Deadline(); ok {
			sawDeadline = true
		}
		n := calls.Add(1)
		if n == 1 {
			return &http.Response{
				StatusCode: http.StatusNotFound,
				Header:     http.Header{"Content-Type": []string{"text/html"}},
				Body:       io.NopCloser(bytes.NewReader([]byte("not found"))),
			}, nil
		}
		return &http.Response{
			StatusCode: http.StatusOK,
			Header:     http.Header{"Content-Type": []string{"application/x-protobuf"}},
			Body:       io.NopCloser(bytes.NewReader([]byte("fallback-ok"))),
		}, nil
	})
	got, err := cli.invokeUnary(context.Background(), PathListDevices, []byte{1})
	if err != nil || string(got) != "fallback-ok" {
		t.Fatalf("404 fallback failed: got=%q err=%v", got, err)
	}
	if calls.Load() != 2 {
		t.Fatalf("expected 2 calls (gRPC + /$rpc) on 404, got %d", calls.Load())
	}
	if !sawDeadline {
		t.Fatal("default 30s timeout was not applied to ctx without deadline")
	}
}

func TestListAllConversationsFailsWhenNormalQueryFails(t *testing.T) {
	cfg := &config.Config{DeviceID: "DEV-1", Locale: "en-US"}
	authMgr := newTestAuthManager(t)

	cli := &Client{
		cfg:     cfg,
		authMgr: authMgr,
	}
	normalReqBytes := proto.EncodeListConversationsRequestWithFilter(cli.buildChatMetadata(), 20, "", proto.ListConversationsFilter{IncludeProjects: true})
	normalFramed := FrameGRPC(normalReqBytes)

	cli.h2Client = &http.Client{
		Transport: roundTripFunc(func(req *http.Request) (*http.Response, error) {
			body, _ := io.ReadAll(req.Body)
			if bytes.Equal(body, normalFramed) {
				return &http.Response{
					StatusCode: http.StatusInternalServerError,
					Header:     http.Header{"Content-Type": []string{"text/plain"}},
					Body:       io.NopCloser(bytes.NewReader([]byte("normal list failed"))),
				}, nil
			}
			// pinned/agent queries succeed (empty response)
			hdr := make(http.Header)
			hdr.Set("Content-Type", "application/grpc")
			hdr.Set("Grpc-Status", "0")
			return &http.Response{
				StatusCode: http.StatusOK,
				Header:     hdr,
				Body:       io.NopCloser(bytes.NewReader(FrameGRPC(nil))),
			}, nil
		}),
	}

	if _, err := cli.ListAllConversations(context.Background(), 20); err == nil {
		t.Fatal("expected error when primary normal conversation list (normalErr) fails")
	}
}

func TestStreamQueryCanceledContextBlocksEmptyAttachments(t *testing.T) {
	cfg := &config.Config{DeviceID: "DEV-1", Locale: "en-US"}
	authMgr := newTestAuthManager(t)

	tmpFile := filepath.Join(t.TempDir(), "sample.txt")
	if err := os.WriteFile(tmpFile, []byte("hello"), 0o600); err != nil {
		t.Fatal(err)
	}

	var processQueryCalled atomic.Bool
	cli := &Client{
		cfg:     cfg,
		authMgr: authMgr,
		h2Client: &http.Client{
			Transport: roundTripFunc(func(req *http.Request) (*http.Response, error) {
				processQueryCalled.Store(true)
				return nil, errors.New("should not reach ProcessQuery")
			}),
		},
	}

	canceledCtx, cancel := context.WithCancel(context.Background())
	cancel()

	_, err := cli.StreamQuery(canceledCtx, proto.ChatQueryParams{
		Text:      "Attachment test",
		FilePaths: []string{tmpFile},
	}, nil)
	if !errors.Is(err, context.Canceled) {
		t.Fatalf("expected context.Canceled for canceled context, got %v", err)
	}
	if processQueryCalled.Load() {
		t.Fatal("ProcessQuery was called with empty attachments on canceled context")
	}
}

func TestSanitizeGRPCMessageRemovesStackTraceAndChannelDump(t *testing.T) {
	raw := "com.google.assistant.boq.bard.application.utils.BardStatusException: Dependency RPC failed%0A%09at com.google.assistant.boq.bard.application.utils.rpcerrorpropagation.BasExceptionHandler.handlerRpcException(BasExceptionHandler.kt:196)%0A%09at java.base/java.lang.Thread.run(Unknown Source)%0ACaused by: com.google.net.rpc3.client.RpcClientException: DEADLINE_EXCEEDED;footprints/Footprints.StSearch;Deadline (9.9997069s) expired in RpcNetChannel; Channel_58296{reachable=true, Server=[2002:a17::1]:9801}%0A%09at com.google.net.rpc3.kotlin.stub.CoroutineRpcStub.unaryFunctionConverter(CoroutineRpcStub.kt:74)"
	gerr := newGRPCStatusError("gRPC error", "13", raw)
	got := gerr.Error()
	if !strings.Contains(got, "Dependency RPC failed: DEADLINE_EXCEEDED; footprints/Footprints.StSearch; Deadline (9.9997069s) expired in RpcNetChannel") {
		t.Fatalf("missing root-cause summary: %s", got)
	}
	for _, forbidden := range []string{"%0A", "BasExceptionHandler", "Channel_58296", "2002:a17"} {
		if strings.Contains(got, forbidden) {
			t.Fatalf("unwanted internal stack/debug info (%s) remained: %s", forbidden, got)
		}
	}
	if !gerr.isTransient() {
		t.Fatal("status=13 + DEADLINE_EXCEEDED error should be classified as transient")
	}
}

func TestInvokeUnaryRetriesTransientReadRPCOnce(t *testing.T) {
	cfg := &config.Config{DeviceID: "DEV-1", Locale: "en-US"}
	authMgr := newTestAuthManager(t)

	// 1) Idempotent read RPC retries once and recovers on transient status=13 (DEADLINE_EXCEEDED).
	var readCalls atomic.Int32
	readCli := &Client{
		cfg:             cfg,
		authMgr:         authMgr,
		unaryRetryDelay: -1,
		h2Client: &http.Client{
			Transport: roundTripFunc(func(req *http.Request) (*http.Response, error) {
				if readCalls.Add(1) == 1 {
					hdr := make(http.Header)
					hdr.Set("Content-Type", "application/grpc")
					hdr.Set("Grpc-Status", "13")
					hdr.Set("Grpc-Message", "Dependency RPC failed%0ACaused by: com.google.net.rpc3.client.RpcClientException: DEADLINE_EXCEEDED;footprints/Footprints.StSearch")
					return &http.Response{
						StatusCode: http.StatusOK,
						Header:     hdr,
						Body:       io.NopCloser(bytes.NewReader(nil)),
					}, nil
				}
				hdr := make(http.Header)
				hdr.Set("Content-Type", "application/grpc")
				hdr.Set("Grpc-Status", "0")
				return &http.Response{
					StatusCode: http.StatusOK,
					Header:     hdr,
					Body:       io.NopCloser(bytes.NewReader(FrameGRPC([]byte("ok")))),
				}, nil
			}),
		},
	}
	got, err := readCli.invokeUnary(context.Background(), PathListConversations, []byte{1})
	if err != nil {
		t.Fatalf("read RPC failed to recover after 1 retry: %v", err)
	}
	if string(got) != "ok" || readCalls.Load() != 2 {
		t.Fatalf("retry result mismatch: got=%q calls=%d", string(got), readCalls.Load())
	}

	// 2) Non-idempotent write RPC must not retry on transient errors.
	var writeCalls atomic.Int32
	writeCli := &Client{
		cfg:             cfg,
		authMgr:         authMgr,
		unaryRetryDelay: -1,
		h2Client: &http.Client{
			Transport: roundTripFunc(func(req *http.Request) (*http.Response, error) {
				writeCalls.Add(1)
				hdr := make(http.Header)
				hdr.Set("Content-Type", "application/grpc")
				hdr.Set("Grpc-Status", "14")
				hdr.Set("Grpc-Message", "UNAVAILABLE")
				return &http.Response{
					StatusCode: http.StatusOK,
					Header:     hdr,
					Body:       io.NopCloser(bytes.NewReader(nil)),
				}, nil
			}),
		},
	}
	if _, err := writeCli.invokeUnary(context.Background(), PathDeleteConversation, []byte{1}); err == nil {
		t.Fatal("expected error on write RPC failure")
	}
	if writeCalls.Load() != 1 {
		t.Fatalf("write RPC must not retry: calls=%d", writeCalls.Load())
	}
}
