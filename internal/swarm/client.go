package swarm

import (
	"context"
	"net"
	"net/http"
	"sync"
)

var unixHTTPClients sync.Map // map[string]*http.Client

// sharedUnixHTTPClient returns a pooled http.Client that dials the given Unix domain socket.
func sharedUnixHTTPClient(sockPath string) *http.Client {
	if existing, ok := unixHTTPClients.Load(sockPath); ok {
		return existing.(*http.Client)
	}
	transport := &http.Transport{
		MaxIdleConns:        16,
		MaxIdleConnsPerHost: 16,
		DialContext: func(dctx context.Context, _, _ string) (net.Conn, error) {
			var d net.Dialer
			return d.DialContext(dctx, "unix", sockPath)
		},
	}
	client := &http.Client{Transport: transport}
	actual, _ := unixHTTPClients.LoadOrStore(sockPath, client)
	return actual.(*http.Client)
}
