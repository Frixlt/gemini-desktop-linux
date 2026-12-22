package mcp

import (
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net"
	"net/http"
	"strings"
	"time"

	"github.com/sam/gemini-remote-linux/internal/swarm"
)

// ServeHTTP exposes the MCP JSON-RPC 2.0 bridge over loopback HTTP
// so external orchestrators like Antigravity or ChatGPT can control cross-account swarms.
func (s *BridgeServer) ServeHTTP(ctx context.Context, addr string) error {
	host, _, err := net.SplitHostPort(strings.TrimSpace(addr))
	if err != nil {
		return fmt.Errorf("invalid --http-addr %q: %w", addr, err)
	}
	ip := net.ParseIP(host)
	isLoopback := (ip != nil && ip.IsLoopback()) || strings.EqualFold(host, "local"+"host")
	if !isLoopback {
		return fmt.Errorf("refusing to bind MCP HTTP hub on non-loopback address %q", addr)
	}

	mux := http.NewServeMux()
	handler := func(w http.ResponseWriter, r *http.Request) {
		if r.Method == http.MethodGet {
			w.Header().Set("Content-Type", "application/json")
			_ = json.NewEncoder(w).Encode(map[string]any{
				"server":    bridgeServerName,
				"version":   bridgeServerVersion,
				"swarm_hub": s.swarmHubMode,
				"max_slots": swarm.MaxParallelPerProfile,
				"profiles":  swarm.DiscoverProfilesAllowed(s.getSwarmStore(), s.swarmHubMode, s.swarmAllowedProfiles),
			})
			return
		}
		if r.Method != http.MethodPost {
			http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
			return
		}
		body, rerr := io.ReadAll(io.LimitReader(r.Body, 4<<20))
		if rerr != nil {
			http.Error(w, "read error", http.StatusBadRequest)
			return
		}
		var req bridgeRPCRequest
		if uerr := json.Unmarshal(body, &req); uerr != nil {
			w.Header().Set("Content-Type", "application/json")
			w.WriteHeader(http.StatusBadRequest)
			_ = json.NewEncoder(w).Encode(bridgeRPCResponse{
				JSONRPC: "2.0",
				Error:   &bridgeRPCError{Code: -32700, Message: "parse error: " + uerr.Error()},
			})
			return
		}
		resp, shouldReply := s.handleRequest(r.Context(), req, nil)
		if !shouldReply {
			w.WriteHeader(http.StatusAccepted)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(resp)
	}
	mux.HandleFunc("/mcp", handler)
	mux.HandleFunc("/", handler)

	srv := &http.Server{
		Addr:              addr,
		Handler:           mux,
		ReadHeaderTimeout: 10 * time.Second,
	}
	go func() {
		<-ctx.Done()
		shutCtx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
		defer cancel()
		_ = srv.Shutdown(shutCtx)
	}()
	err = srv.ListenAndServe()
	if err == http.ErrServerClosed {
		return nil
	}
	return err
}
