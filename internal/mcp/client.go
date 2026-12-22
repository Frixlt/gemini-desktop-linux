package mcp

import (
	"context"
	"net"
	"net/http"
	"time"
)

// newDaemonUnixHTTPClient creates a shared HTTP client for subscribing to the local daemon's Unix socket SSE stream.
func newDaemonUnixHTTPClient(sockPath string) *http.Client {
	dialer := &net.Dialer{Timeout: 2 * time.Second}
	transport := &http.Transport{
		DialContext: func(dctx context.Context, _, _ string) (net.Conn, error) {
			return dialer.DialContext(dctx, "unix", sockPath)
		},
		ResponseHeaderTimeout: 3 * time.Second,
	}
	return &http.Client{Transport: transport}
}
