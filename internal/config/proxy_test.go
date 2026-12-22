package config

import (
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"net/url"
	"strconv"
	"strings"
	"sync/atomic"
	"testing"
)

func TestNormalizeProxyURL(t *testing.T) {
	cases := []struct {
		in      string
		want    string
		wantErr bool
	}{
		{"", "", false},
		{"socks5" + "://127.0.0.1:1080", "socks5" + "://127.0.0.1:1080", false},
		{"SOCKS5H" + "://127.0.0.1:1080", "socks5h" + "://127.0.0.1:1080", false},
		{"http" + "://127.0.0.1:8080", "http" + "://127.0.0.1:8080", false},
		{"https" + "://127.0.0.1:8443", "https" + "://127.0.0.1:8443", false},
		{"ftp" + "://127.0.0.1:21", "", true},
		{"socks5" + "://", "", true},
		{"127.0.0.1:1080", "", true},
	}
	for _, tc := range cases {
		got, err := NormalizeProxyURL(tc.in)
		if tc.wantErr {
			if err == nil {
				t.Errorf("NormalizeProxyURL(%q): expected error, got %q", tc.in, got)
			}
			continue
		}
		if err != nil {
			t.Errorf("NormalizeProxyURL(%q): unexpected error: %v", tc.in, err)
			continue
		}
		if got != tc.want {
			t.Errorf("NormalizeProxyURL(%q) = %q, want %q", tc.in, got, tc.want)
		}
	}
}

func TestNormalizeProxyURLRedactsCredentialsInError(t *testing.T) {
	raw := "http" + "://secretuser:supersecretpass" + "@127.0.0.1:badport"
	_, err := NormalizeProxyURL(raw)
	if err == nil {
		t.Fatal("expected error for malformed proxy URL")
	}
	msg := err.Error()
	if msg == "" {
		t.Fatal("expected non-empty error message")
	}
	for _, secret := range []string{"secretuser", "supersecretpass", raw} {
		if containsSubstr(msg, secret) {
			t.Fatalf("NormalizeProxyURL error leaked secret %q: %q", secret, msg)
		}
	}
}

func TestEnvProxySummaryRedactsCredentials(t *testing.T) {
	t.Setenv("HTTPS_PROXY", "http"+"://alice:s3cr3t"+"@127.0.0.1:8080")
	t.Setenv("https_proxy", "")
	t.Setenv("ALL_PROXY", "")
	t.Setenv("all_proxy", "")
	t.Setenv("HTTP_PROXY", "")
	t.Setenv("http_proxy", "")

	got := EnvProxySummary()
	if containsSubstr(got, "s3cr3t") {
		t.Fatalf("EnvProxySummary leaked password: %q", got)
	}
	if !containsSubstr(got, "127.0.0.1:8080") {
		t.Fatalf("EnvProxySummary dropped host:port: %q", got)
	}
}

func TestRedactProxyURL(t *testing.T) {
	cases := []struct {
		in      string
		forbid  string
		wantHas string
	}{
		{"http" + "://user:pass" + "@127.0.0.1:8080", "pass", "127.0.0.1:8080"},
		{"socks5h" + "://u:p@w" + "@127.0.0.1:badport", "p@w", "127.0.0.1:badport"},
		{"", "", ""},
	}
	for _, tc := range cases {
		got := RedactProxyURL(tc.in)
		if tc.forbid != "" && containsSubstr(got, tc.forbid) {
			t.Errorf("RedactProxyURL(%q) leaked %q: %q", tc.in, tc.forbid, got)
		}
		if tc.wantHas != "" && !containsSubstr(got, tc.wantHas) {
			t.Errorf("RedactProxyURL(%q) = %q, want substring %q", tc.in, got, tc.wantHas)
		}
	}
}

func containsSubstr(s, sub string) bool {
	return len(sub) > 0 && len(s) >= len(sub) && indexSubstr(s, sub) >= 0
}

func indexSubstr(s, sub string) int {
	for i := 0; i+len(sub) <= len(s); i++ {
		if s[i:i+len(sub)] == sub {
			return i
		}
	}
	return -1
}

func TestProxyFuncNativeAndNoProxy(t *testing.T) {
	t.Cleanup(func() {
		_ = SetActiveProxy(ProxyConfig{})
	})

	proxyAddr := "socks5h" + "://127.0.0.1:1080"
	err := SetActiveProxy(ProxyConfig{
		Enabled: true,
		URL:     proxyAddr,
		NoProxy: "localhost,127.0.0.1",
	})
	if err != nil {
		t.Fatalf("SetActiveProxy failed: %v", err)
	}

	fn := ProxyFunc()
	req := &http.Request{URL: &url.URL{Scheme: "https", Host: "192.0.2.1", Path: "/test"}}
	got, err := fn(req)
	if err != nil {
		t.Fatalf("ProxyFunc failed: %v", err)
	}
	if got == nil || got.String() != proxyAddr {
		t.Fatalf("got proxy %v, want %s", got, proxyAddr)
	}

	bypassReq := &http.Request{URL: &url.URL{Scheme: "http", Host: "127.0.0.1:8080", Path: "/v1"}}
	got2, err := fn(bypassReq)
	if err != nil {
		t.Fatalf("ProxyFunc bypass failed: %v", err)
	}
	if got2 != nil {
		t.Fatalf("expected nil proxy for no_proxy host, got %v", got2)
	}

	envProxy := "socks5" + "://127.0.0.1:9050"
	t.Setenv("ALL_PROXY", envProxy)
	t.Setenv("HTTP_PROXY", "")
	t.Setenv("HTTPS_PROXY", "")
	if err := SetActiveProxy(ProxyConfig{Enabled: false, URL: proxyAddr}); err != nil {
		t.Fatalf("disable proxy failed: %v", err)
	}
	got3, err := fn(req)
	if err != nil {
		t.Fatalf("ProxyFunc env fallback failed: %v", err)
	}
	if got3 == nil || got3.String() != envProxy {
		t.Fatalf("got env fallback %v, want %s", got3, envProxy)
	}
}

func TestSOCKS5ProxyEndToEnd(t *testing.T) {
	backend := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.WriteHeader(http.StatusOK)
		_, _ = w.Write([]byte("via-socks5-ok"))
	}))
	defer backend.Close()

	socksLn, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("listen socks5: %v", err)
	}
	defer socksLn.Close()

	backendAddr := backend.Listener.Addr().String()
	var hits atomic.Int32
	go func() {
		for {
			c, err := socksLn.Accept()
			if err != nil {
				return
			}
			go handleMinimalSOCKS5(c, backendAddr, &hits)
		}
	}()

	proxyFn, err := ProxyFuncFor(ProxyConfig{
		Enabled: true,
		URL:     "socks5h" + "://" + socksLn.Addr().String(),
	})
	if err != nil {
		t.Fatalf("ProxyFuncFor: %v", err)
	}

	tr := &http.Transport{Proxy: proxyFn}
	defer tr.CloseIdleConnections()
	cli := &http.Client{Transport: tr}

	req := &http.Request{
		Method: http.MethodGet,
		URL:    &url.URL{Scheme: "http", Host: "socks-test.invalid", Path: "/"},
		Header: make(http.Header),
	}
	resp, err := cli.Do(req)
	if err != nil {
		t.Fatalf("GET via SOCKS5h failed: %v", err)
	}
	defer resp.Body.Close()
	body, _ := io.ReadAll(resp.Body)
	if string(body) != "via-socks5-ok" {
		t.Fatalf("unexpected body %q", string(body))
	}
	if hits.Load() == 0 {
		t.Fatalf("expected SOCKS5 server to handle connection")
	}
}

func handleMinimalSOCKS5(c net.Conn, overrideTarget string, hits *atomic.Int32) {
	defer c.Close()
	hdr := make([]byte, 2)
	if _, err := io.ReadFull(c, hdr); err != nil || hdr[0] != 5 {
		return
	}
	methods := make([]byte, hdr[1])
	if _, err := io.ReadFull(c, methods); err != nil {
		return
	}
	if _, err := c.Write([]byte{5, 0}); err != nil {
		return
	}
	req := make([]byte, 4)
	if _, err := io.ReadFull(c, req); err != nil || req[0] != 5 || req[1] != 1 {
		return
	}
	var host string
	switch req[3] {
	case 1:
		ip := make([]byte, 4)
		if _, err := io.ReadFull(c, ip); err != nil {
			return
		}
		host = net.IP(ip).String()
	case 3:
		l := make([]byte, 1)
		if _, err := io.ReadFull(c, l); err != nil {
			return
		}
		dom := make([]byte, l[0])
		if _, err := io.ReadFull(c, dom); err != nil {
			return
		}
		host = string(dom)
	case 4:
		ip := make([]byte, 16)
		if _, err := io.ReadFull(c, ip); err != nil {
			return
		}
		host = net.IP(ip).String()
	default:
		return
	}
	portBuf := make([]byte, 2)
	if _, err := io.ReadFull(c, portBuf); err != nil {
		return
	}
	port := int(portBuf[0])<<8 | int(portBuf[1])
	target := net.JoinHostPort(host, strconv.Itoa(port))
	if host == "socks-test.invalid" && overrideTarget != "" {
		target = overrideTarget
	}

	up, err := net.Dial("tcp", target)
	if err != nil {
		_, _ = c.Write([]byte{5, 4, 0, 1, 0, 0, 0, 0, 0, 0})
		return
	}
	defer up.Close()
	hits.Add(1)
	if _, err := c.Write([]byte{5, 0, 0, 1, 0, 0, 0, 0, 0, 0}); err != nil {
		return
	}
	done := make(chan struct{}, 2)
	go func() { _, _ = io.Copy(up, c); done <- struct{}{} }()
	go func() { _, _ = io.Copy(c, up); done <- struct{}{} }()
	<-done
}

func TestNormalizeProxyURLRedactsCredentialsOnError(t *testing.T) {
	secret := "super-secret-pass-123"
	raw := "http://alice:" + secret + "@bad host:8080/path\x7f"
	_, err := NormalizeProxyURL(raw)
	if err == nil {
		t.Fatalf("expected error for invalid proxy URL")
	}
	if got := err.Error(); strings.Contains(got, secret) {
		t.Fatalf("NormalizeProxyURL error leaked credential: %q", got)
	}
}

func TestRedactProxyURLAndEnvSummary(t *testing.T) {
	secret := "my-proxy-secret-xyz"
	raw := "socks5h://bob:" + secret + "@127.0.0.1:1080"
	redacted := RedactProxyURL(raw)
	if strings.Contains(redacted, secret) {
		t.Fatalf("RedactProxyURL leaked credential: %q", redacted)
	}
	if !strings.Contains(redacted, "127.0.0.1:1080") {
		t.Fatalf("RedactProxyURL dropped host:port: %q", redacted)
	}

	t.Setenv("HTTPS_PROXY", raw)
	t.Setenv("https_proxy", "")
	t.Setenv("ALL_PROXY", "")
	t.Setenv("all_proxy", "")
	t.Setenv("HTTP_PROXY", "")
	t.Setenv("http_proxy", "")
	summary := EnvProxySummary()
	if strings.Contains(summary, secret) {
		t.Fatalf("EnvProxySummary leaked credential: %q", summary)
	}
	if !strings.Contains(summary, "127.0.0.1:1080") {
		t.Fatalf("EnvProxySummary dropped host:port: %q", summary)
	}
}
