package robin

import (
	"bufio"
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"net/url"
	"sync/atomic"
	"testing"
)

func TestProxyFuncFromEnv(t *testing.T) {
	t.Run("HTTPS_PROXY", func(t *testing.T) {
		want := (&url.URL{Scheme: "http", Host: "127.0.0.1:8080"}).String()
		t.Setenv("HTTP_PROXY", "")
		t.Setenv("http_proxy", "")
		t.Setenv("HTTPS_PROXY", want)
		t.Setenv("https_proxy", "")
		t.Setenv("ALL_PROXY", "")
		t.Setenv("all_proxy", "")
		t.Setenv("NO_PROXY", "")
		t.Setenv("no_proxy", "")

		fn := proxyFuncFromEnv()
		reqURL := &url.URL{Scheme: "https", Host: DefaultHost, Path: PathListDevices}
		req, _ := http.NewRequest(http.MethodPost, reqURL.String(), nil)
		u, err := fn(req)
		if err != nil {
			t.Fatalf("unexpected error: %v", err)
		}
		if u == nil || u.String() != want {
			t.Fatalf("got proxy %v, want %s", u, want)
		}
	})

	t.Run("ALL_PROXY fallback with NO_PROXY", func(t *testing.T) {
		want := (&url.URL{Scheme: "socks5h", Host: "127.0.0.1:1080"}).String()
		t.Setenv("HTTP_PROXY", "")
		t.Setenv("http_proxy", "")
		t.Setenv("HTTPS_PROXY", "")
		t.Setenv("https_proxy", "")
		t.Setenv("ALL_PROXY", want)
		t.Setenv("all_proxy", "")
		t.Setenv("NO_PROXY", "localhost,127.0.0.1")
		t.Setenv("no_proxy", "")

		fn := proxyFuncFromEnv()
		reqURL := &url.URL{Scheme: "https", Host: DefaultHost, Path: PathListDevices}
		req, _ := http.NewRequest(http.MethodPost, reqURL.String(), nil)
		u, err := fn(req)
		if err != nil {
			t.Fatalf("unexpected error: %v", err)
		}
		if u == nil || u.String() != want {
			t.Fatalf("got proxy %v, want %s", u, want)
		}

		localURL := &url.URL{Scheme: "http", Host: "127.0.0.1:9999", Path: "/health"}
		localReq, _ := http.NewRequest(http.MethodGet, localURL.String(), nil)
		u2, err := fn(localReq)
		if err != nil {
			t.Fatalf("unexpected error: %v", err)
		}
		if u2 != nil {
			t.Fatalf("expected nil proxy for NO_PROXY host, got %v", u2)
		}
	})
}

func TestH2TransportUsesHTTPConnectProxy(t *testing.T) {
	// Target HTTP/2 TLS server
	target := httptest.NewUnstartedServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.ProtoMajor != 2 {
			t.Errorf("expected HTTP/2, got %s", r.Proto)
		}
		w.Header().Set("Content-Type", "application/grpc")
		w.Header().Set("Trailer", "Grpc-Status")
		w.WriteHeader(http.StatusOK)
		_, _ = w.Write(FrameGRPC([]byte("ok")))
		w.Header().Set("Grpc-Status", "0")
	}))
	target.EnableHTTP2 = true
	target.StartTLS()
	defer target.Close()

	// Minimal HTTP CONNECT proxy server
	var connectHits atomic.Int32
	proxyLn, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatalf("listen proxy: %v", err)
	}
	defer proxyLn.Close()

	go func() {
		for {
			clientConn, err := proxyLn.Accept()
			if err != nil {
				return
			}
			go func(c net.Conn) {
				defer c.Close()
				br := bufio.NewReader(c)
				req, err := http.ReadRequest(br)
				if err != nil || req.Method != http.MethodConnect {
					return
				}
				connectHits.Add(1)
				upConn, err := net.Dial("tcp", req.Host)
				if err != nil {
					_, _ = io.WriteString(c, "HTTP/1.1 502 Bad Gateway\r\n\r\n")
					return
				}
				defer upConn.Close()
				_, _ = io.WriteString(c, "HTTP/1.1 200 Connection Established\r\n\r\n")
				go func() { _, _ = io.Copy(upConn, br) }()
				_, _ = io.Copy(c, upConn)
			}(clientConn)
		}
	}()

	proxyURL := &url.URL{Scheme: "http", Host: proxyLn.Addr().String()}
	tr := newH2Transport(http.ProxyURL(proxyURL))
	tr.TLSClientConfig = target.Client().Transport.(*http.Transport).TLSClientConfig.Clone()
	tr.TLSClientConfig.NextProtos = []string{"h2"}

	cli := &http.Client{Transport: tr}
	resp, err := cli.Post(target.URL+"/test", "application/grpc", nil)
	if err != nil {
		t.Fatalf("h2 request via CONNECT proxy failed: %v", err)
	}
	defer resp.Body.Close()

	if resp.ProtoMajor != 2 {
		t.Fatalf("expected HTTP/2 response, got %s", resp.Proto)
	}
	payload, err := ReadGRPCFrame(resp.Body)
	if err != nil {
		t.Fatalf("ReadGRPCFrame failed: %v", err)
	}
	if string(payload) != "ok" {
		t.Fatalf("unexpected payload %q", string(payload))
	}
	if connectHits.Load() < 1 {
		t.Fatalf("expected CONNECT proxy to be used, hits=%d", connectHits.Load())
	}
}
