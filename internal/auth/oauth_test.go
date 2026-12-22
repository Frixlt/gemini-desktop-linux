package auth

import (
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
)

type roundTripFunc func(*http.Request) (*http.Response, error)

func (f roundTripFunc) RoundTrip(req *http.Request) (*http.Response, error) {
	return f(req)
}

func TestExtractCredentialsFromApp(t *testing.T) {
	tmpDir := t.TempDir()
	macOSDir := filepath.Join(tmpDir, "Gemini.app", "Contents", "MacOS")
	if err := os.MkdirAll(macOSDir, 0o755); err != nil {
		t.Fatal(err)
	}
	binPath := filepath.Join(macOSDir, "Gemini")

	wantID := "123456789012-abcdefghijklmnopqrstuvwx12345678.apps.googleusercontent.com"
	wantSecret := "GOCSPX-TestSecretValue1234567890ABC"
	xorKey := byte(0x5a)
	maskedSecret := make([]byte, len(wantSecret))
	for i := 0; i < len(wantSecret); i++ {
		maskedSecret[i] = wantSecret[i] ^ xorKey
	}

	var payload []byte
	payload = append(payload, make([]byte, 128)...)
	payload = append(payload, []byte(wantID)...)
	payload = append(payload, make([]byte, 64)...)
	payload = append(payload, maskedSecret...)
	payload = append(payload, make([]byte, 128)...)

	if err := os.WriteFile(binPath, payload, 0o755); err != nil {
		t.Fatal(err)
	}

	gotID, gotSecret, err := ExtractCredentialsFromApp(filepath.Join(tmpDir, "Gemini.app"))
	if err != nil {
		t.Fatalf("ExtractCredentialsFromApp failed: %v", err)
	}
	if gotID != wantID {
		t.Fatalf("ClientID mismatch: got=%q, want=%q", gotID, wantID)
	}
	if gotSecret != wantSecret {
		t.Fatalf("ClientSecret mismatch: got=%q, want=%q", gotSecret, wantSecret)
	}
}

func TestRefreshSingleflightFirstCallerCancelIsolation(t *testing.T) {
	t.Setenv("XDG_CONFIG_HOME", t.TempDir())

	started := make(chan struct{})
	release := make(chan struct{})
	var httpCalls atomic.Int32

	m := &Manager{
		clientID:     "test-client-id",
		clientSecret: "test-client-secret",
		token: &TokenData{
			RefreshToken: "1//refresh-test",
			Expiry:       time.Now().Add(-time.Hour),
		},
		httpClient: &http.Client{
			Transport: roundTripFunc(func(req *http.Request) (*http.Response, error) {
				httpCalls.Add(1)
				close(started)
				<-release
				if req.Context().Err() != nil {
					return nil, req.Context().Err()
				}
				return &http.Response{
					StatusCode: http.StatusOK,
					Header:     make(http.Header),
					Body:       io.NopCloser(strings.NewReader(`{"access_token":"ya29.fresh-token","expires_in":3600,"token_type":"Bearer"}`)),
				}, nil
			}),
		},
	}

	ctx1, cancel1 := context.WithCancel(context.Background())
	errCh1 := make(chan error, 1)
	go func() {
		_, err := m.AccessToken(ctx1)
		errCh1 <- err
	}()

	<-started

	tokCh2 := make(chan string, 1)
	errCh2 := make(chan error, 1)
	go func() {
		tok, err := m.AccessToken(context.Background())
		tokCh2 <- tok
		errCh2 <- err
	}()

	// Even if the first caller cancels, it must return ctx.Err() immediately while the background refresh and second waiter succeed.
	time.Sleep(15 * time.Millisecond)
	cancel1()

	select {
	case err := <-errCh1:
		if !errors.Is(err, context.Canceled) {
			t.Fatalf("first caller must return context.Canceled: %v", err)
		}
	case <-time.After(500 * time.Millisecond):
		t.Fatal("first caller did not return immediately after ctx cancellation")
	}

	close(release)
	if err := <-errCh2; err != nil {
		t.Fatalf("second waiter must receive refreshed token: %v", err)
	}
	if tok := <-tokCh2; tok != "ya29.fresh-token" {
		t.Fatalf("second waiter token mismatch: %q", tok)
	}
	if got := httpCalls.Load(); got != 1 {
		t.Fatalf("expected 1 singleflight HTTP call, got %d", got)
	}
}

func TestDoRefreshAndExchangeRejectEmptyAccessToken(t *testing.T) {
	t.Setenv("XDG_CONFIG_HOME", t.TempDir())
	t.Setenv("GEMINI_REMOTE_CLIENT_ID", "test-client-id")
	t.Setenv("GEMINI_REMOTE_CLIENT_SECRET", "test-client-secret")

	m := &Manager{
		clientID:     "test-client-id",
		clientSecret: "test-client-secret",
		httpClient: &http.Client{
			Transport: roundTripFunc(func(req *http.Request) (*http.Response, error) {
				return &http.Response{
					StatusCode: http.StatusOK,
					Header:     make(http.Header),
					Body:       io.NopCloser(strings.NewReader(`{"access_token":"   ","expires_in":3600}`)),
				}, nil
			}),
		},
	}

	if _, err := m.doRefreshHTTP(context.Background(), "1//refresh"); err == nil {
		t.Fatal("doRefreshHTTP did not reject empty access_token response")
	}
	if err := m.exchangeCode(context.Background(), "code", "verifier", "http://127.0.0.1:9999"); err == nil {
		t.Fatal("exchangeCode did not reject empty access_token response")
	}
}

func TestImportTokenRefreshViaSingleflight(t *testing.T) {
	t.Setenv("XDG_CONFIG_HOME", t.TempDir())

	m := &Manager{
		clientID:     "test-client-id",
		clientSecret: "test-client-secret",
		httpClient: &http.Client{
			Transport: roundTripFunc(func(req *http.Request) (*http.Response, error) {
				return &http.Response{
					StatusCode: http.StatusOK,
					Header:     make(http.Header),
					Body:       io.NopCloser(strings.NewReader(`{"access_token":"ya29.imported","expires_in":3600,"token_type":"Bearer"}`)),
				}, nil
			}),
		},
	}

	if err := m.ImportToken(context.Background(), "1//my-refresh-token"); err != nil {
		t.Fatalf("ImportToken(refresh) failed: %v", err)
	}
	tok, err := m.AccessToken(context.Background())
	if err != nil || tok != "ya29.imported" {
		t.Fatalf("AccessToken mismatch after ImportToken: tok=%q err=%v", tok, err)
	}
}

func TestHotReloadTokenFromDisk(t *testing.T) {
	t.Setenv("XDG_CONFIG_HOME", t.TempDir())

	cfgDir := filepath.Join(os.Getenv("XDG_CONFIG_HOME"), "gemini-remote")
	if err := os.MkdirAll(cfgDir, 0o700); err != nil {
		t.Fatal(err)
	}
	tokPath := filepath.Join(cfgDir, "token.json")
	future := time.Now().Add(time.Hour).UTC().Format(time.RFC3339)

	// 1. Initial stale token without refresh_token
	if err := os.WriteFile(tokPath, []byte(`{"access_token":"ya29.stale","expiry":"`+future+`"}`), 0o600); err != nil {
		t.Fatal(err)
	}
	m := NewManager()
	if err := m.LoadFromDisk(); err != nil {
		t.Fatalf("LoadFromDisk failed: %v", err)
	}

	// 2. External `gemini-remote login` writes a fresher token with newer mtime
	newerTime := time.Now().Add(5 * time.Second)
	if err := os.WriteFile(tokPath, []byte(`{"access_token":"ya29.fresh-from-disk","refresh_token":"1//new-refresh","expiry":"`+future+`"}`), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Chtimes(tokPath, newerTime, newerTime); err != nil {
		t.Fatal(err)
	}

	// 3. ForceRefresh should immediately pick up the new token from disk without failing on missing refresh_token
	got, err := m.ForceRefresh(context.Background())
	if err != nil {
		t.Fatalf("ForceRefresh should hot-reload newer token.json, got err: %v", err)
	}
	if got != "ya29.fresh-from-disk" {
		t.Fatalf("expected ya29.fresh-from-disk, got %q", got)
	}
}

func TestImportTokenRefreshFailurePreservesExistingToken(t *testing.T) {
	t.Setenv("XDG_CONFIG_HOME", t.TempDir())

	m := &Manager{
		clientID:     "test-client-id",
		clientSecret: "test-client-secret",
		token: &TokenData{
			AccessToken:  "ya29.existing-valid",
			RefreshToken: "1//existing-refresh",
			Expiry:       time.Now().Add(time.Hour),
		},
		httpClient: &http.Client{
			Transport: roundTripFunc(func(req *http.Request) (*http.Response, error) {
				return &http.Response{
					StatusCode: http.StatusBadRequest,
					Header:     make(http.Header),
					Body:       io.NopCloser(strings.NewReader(`{"error":"invalid_grant"}`)),
				}, nil
			}),
		},
	}

	if err := m.ImportToken(context.Background(), "1//bad-refresh-token"); err == nil {
		t.Fatal("expected ImportToken to fail on HTTP 400 refresh response")
	}
	if m.token == nil || m.token.AccessToken != "ya29.existing-valid" || m.token.RefreshToken != "1//existing-refresh" {
		t.Fatalf("existing in-memory token was overwritten after failed ImportToken: %+v", m.token)
	}
}

