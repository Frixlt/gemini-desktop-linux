package mcp

import (
	"bufio"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"strings"
	"sync"
)

// ServeStdio reads newline-delimited JSON-RPC 2.0 requests from r and writes responses to w.
func (s *BridgeServer) ServeStdio(ctx context.Context, r io.Reader, w io.Writer) error {
	sc := bufio.NewScanner(r)
	sc.Buffer(make([]byte, 64*1024), 8<<20)

	serveCtx, serveCancel := context.WithCancel(ctx)
	var wg sync.WaitGroup
	var writeErrMu sync.Mutex
	var firstWriteErr error
	recordWriteErr := func(err error) {
		if err == nil {
			return
		}
		writeErrMu.Lock()
		if firstWriteErr == nil {
			firstWriteErr = err
		}
		writeErrMu.Unlock()
		serveCancel()
		s.cancelAllJobs()
	}

	var (
		inflightMu sync.Mutex
		inflight   = make(map[string]context.CancelFunc)
	)
	cancelInflight := func(rawID json.RawMessage) {
		key := canonicalRPCID(rawID)
		if key == "" {
			return
		}
		inflightMu.Lock()
		cancel := inflight[key]
		inflightMu.Unlock()
		if cancel != nil {
			cancel()
		}
	}

	// Cancel all remaining background jobs when the server context ends.
	stopWatch := make(chan struct{})
	go func() {
		select {
		case <-serveCtx.Done():
			s.cancelAllJobs()
		case <-stopWatch:
		}
	}()
	defer func() {
		serveCancel()
		s.cancelAllJobs()
		wg.Wait()
		close(stopWatch)
	}()

	emitNotify := func(method string, params any) {
		recordWriteErr(s.writeNotification(w, method, params))
	}

	for sc.Scan() {
		if serveCtx.Err() != nil {
			serveCancel()
			s.cancelAllJobs()
			wg.Wait()
			return serveCtx.Err()
		}
		line := strings.TrimSpace(sc.Text())
		if line == "" {
			continue
		}

		var req bridgeRPCRequest
		if err := json.Unmarshal([]byte(line), &req); err != nil {
			if werr := s.writeResponse(w, bridgeRPCResponse{
				JSONRPC: "2.0",
				ID:      json.RawMessage("null"),
				Error:   &bridgeRPCError{Code: -32700, Message: fmt.Sprintf("JSON parse error: %v", err)},
			}); werr != nil {
				recordWriteErr(werr)
				wg.Wait()
				return werr
			}
			continue
		}

		if req.Method == "notifications/cancelled" {
			var cp cancelledNotificationParams
			if len(req.Params) > 0 && json.Unmarshal(req.Params, &cp) == nil {
				cancelInflight(cp.RequestID)
			}
			continue
		}

		// Handle tools/call concurrently so ping, wait, cancel, and status calls are never blocked during long waits.
		if req.Method == "tools/call" {
			reqCtx, reqCancel := context.WithCancel(serveCtx)
			reqKey := canonicalRPCID(req.ID)
			if reqKey != "" {
				inflightMu.Lock()
				inflight[reqKey] = reqCancel
				inflightMu.Unlock()
			}
			wg.Add(1)
			go func(req bridgeRPCRequest, rctx context.Context, rcancel context.CancelFunc, rkey string) {
				defer func() {
					if rkey != "" {
						inflightMu.Lock()
						delete(inflight, rkey)
						inflightMu.Unlock()
					}
					rcancel()
					wg.Done()
				}()
				resp, send := s.handleRequest(rctx, req, emitNotify)
				if !send {
					return
				}
				recordWriteErr(s.writeResponse(w, resp))
			}(req, reqCtx, reqCancel, reqKey)
			continue
		}

		resp, send := s.handleRequest(serveCtx, req, emitNotify)
		if !send {
			continue
		}
		if err := s.writeResponse(w, resp); err != nil {
			recordWriteErr(err)
			wg.Wait()
			return err
		}
	}
	serveCancel()
	s.cancelAllJobs()
	wg.Wait()
	if err := sc.Err(); err != nil {
		return err
	}
	writeErrMu.Lock()
	defer writeErrMu.Unlock()
	return firstWriteErr
}

func (s *BridgeServer) writeResponse(w io.Writer, resp bridgeRPCResponse) error {
	b, err := json.Marshal(resp)
	if err != nil {
		return err
	}
	s.writeMu.Lock()
	defer s.writeMu.Unlock()
	_, err = w.Write(append(b, '\n'))
	return err
}

func (s *BridgeServer) writeNotification(w io.Writer, method string, params any) error {
	b, err := json.Marshal(bridgeRPCNotification{
		JSONRPC: "2.0",
		Method:  method,
		Params:  params,
	})
	if err != nil {
		return err
	}
	s.writeMu.Lock()
	defer s.writeMu.Unlock()
	_, err = w.Write(append(b, '\n'))
	return err
}

func parseMCPLogLevel(level string) int32 {
	switch strings.ToLower(strings.TrimSpace(level)) {
	case "debug":
		return 1
	case "info":
		return 2
	case "notice":
		return 3
	case "warning":
		return 4
	case "error", "critical", "alert", "emergency":
		return 5
	default:
		return 2
	}
}

func (s *BridgeServer) infoLoggingEnabled() bool {
	lvl := s.logLevel.Load()
	return lvl > 0 && lvl <= 2
}

func (s *BridgeServer) handleRequest(ctx context.Context, req bridgeRPCRequest, notify func(method string, params any)) (bridgeRPCResponse, bool) {
	isNotification := len(req.ID) == 0 || string(req.ID) == "null"

	switch req.Method {
	case "initialize":
		protoVer := bridgeDefaultProtocolVersion
		var p struct {
			ProtocolVersion string `json:"protocolVersion"`
		}
		if len(req.Params) > 0 && json.Unmarshal(req.Params, &p) == nil && strings.TrimSpace(p.ProtocolVersion) != "" {
			protoVer = strings.TrimSpace(p.ProtocolVersion)
		}
		return bridgeRPCResponse{
			JSONRPC: "2.0",
			ID:      req.ID,
			Result: map[string]any{
				"protocolVersion": protoVer,
				"capabilities": map[string]any{
					"tools":   map[string]any{},
					"logging": map[string]any{},
				},
				"serverInfo": map[string]any{
					"name":    bridgeServerName,
					"version": bridgeServerVersion,
				},
			},
		}, true

	case "notifications/initialized", "notifications/cancelled":
		return bridgeRPCResponse{}, false

	case "logging/setLevel":
		var p struct {
			Level string `json:"level"`
		}
		if len(req.Params) > 0 {
			_ = json.Unmarshal(req.Params, &p)
		}
		s.logLevel.Store(parseMCPLogLevel(p.Level))
		if isNotification {
			return bridgeRPCResponse{}, false
		}
		return bridgeRPCResponse{
			JSONRPC: "2.0",
			ID:      req.ID,
			Result:  map[string]any{},
		}, true

	case "ping":
		if isNotification {
			return bridgeRPCResponse{}, false
		}
		return bridgeRPCResponse{
			JSONRPC: "2.0",
			ID:      req.ID,
			Result:  map[string]any{},
		}, true

	case "tools/list":
		return bridgeRPCResponse{
			JSONRPC: "2.0",
			ID:      req.ID,
			Result: map[string]any{
				"tools": s.toolDefinitions(),
			},
		}, true

	case "tools/call":
		var params bridgeToolCallParams
		if err := json.Unmarshal(req.Params, &params); err != nil {
			if isNotification {
				return bridgeRPCResponse{}, false
			}
			return bridgeRPCResponse{
				JSONRPC: "2.0",
				ID:      req.ID,
				Error:   &bridgeRPCError{Code: -32602, Message: fmt.Sprintf("tools/call argument parse error: %v", err)},
			}, true
		}
		res := s.callTool(ctx, params, notify)
		if isNotification {
			return bridgeRPCResponse{}, false
		}
		return bridgeRPCResponse{
			JSONRPC: "2.0",
			ID:      req.ID,
			Result:  res,
		}, true

	default:
		if isNotification {
			return bridgeRPCResponse{}, false
		}
		return bridgeRPCResponse{
			JSONRPC: "2.0",
			ID:      req.ID,
			Error:   &bridgeRPCError{Code: -32601, Message: fmt.Sprintf("unsupported method: %s", req.Method)},
		}, true
	}
}

func (s *BridgeServer) toolDefinitions() []bridgeToolDef {
	defs := []bridgeToolDef{
		{
			Name:        "gemini_remote_run",
			Description: "Delegate a task or prompt to the Gemini remote-PC agent/MCP quota. Uses adaptive inline wait (default 20-25s to complete short tasks in one turn or return the first briefing, or explicit wait_seconds up to 150s) and returns status='running' with progress (status_text, live_tool, last_tool, thoughts_tail, recent_tools) and a job_id before MCP client timeouts; continue awaiting with gemini_remote_wait.",
			InputSchema: map[string]any{
				"type": "object",
				"properties": map[string]any{
					"prompt": map[string]any{
						"type":        "string",
						"description": "The prompt or task to execute via gemini-remote.",
					},
					"model": map[string]any{
						"type":        "string",
						"description": "Optional Gemini model ID or display title (from gemini_remote_models). Uses configured default_model when omitted.",
					},
					"thinking_level": map[string]any{
						"type":        "string",
						"enum":        []string{"auto", "low", "medium", "high"},
						"description": "Optional thinking level override (auto, low, medium, high). Uses configured default_thinking_level when omitted.",
					},
					"conversation_id": map[string]any{
						"type":        "string",
						"description": "Optional existing conversation_id to continue a multi-turn session.",
					},
					"device_id": map[string]any{
						"type":        "string",
						"description": "Optional target remote device ID. Defaults to configured default_device_id or the local PC.",
					},
					"agent_task": map[string]any{
						"type":        "boolean",
						"description": "Whether to run in remote-PC agent/MCP mode (FeatureModeJanusRemy). Defaults to configured default_agent_task (true).",
					},
					"temporary": map[string]any{
						"type":        "boolean",
						"description": "Whether to run as a temporary conversation not saved in history.",
					},
					"file_paths": map[string]any{
						"type":        "array",
						"items":       map[string]any{"type": "string"},
						"description": "Optional local file paths to attach to the prompt.",
					},
					"wait_seconds": map[string]any{
						"type":        "integer",
						"minimum":     0,
						"maximum":     150,
						"description": "Optional fixed seconds to wait inline before returning a running job_id (omit for adaptive 20-25s inline wait, 0 = detach immediately, max 150).",
					},
					"working_directory": map[string]any{
						"type":        "string",
						"description": "Absolute path of the caller's current project/workspace. Pass it so the remote agent runs commands and resolves files there. Must be inside a connected folder. Defaults to the bridge process cwd when that is inside a connected folder.",
					},
					"computer_use": map[string]any{
						"type":        "string",
						"enum":        []string{computerUseAuto, computerUseFast, computerUseNormal},
						"description": "Set this to let Gemini see this computer's screen and use the mouse and keyboard for the prompt. auto follows the user's own setting. fast (about 10-40s, needs the user's API key and costs them a little) handles one self-contained request and cannot be combined with conversation_id, file_paths, model or thinking_level. normal goes through a Gemini chat. The user is asked before an app is used, unless they allowed it; only one task can use the screen at a time.",
					},
					"swarm_id": map[string]any{
						"type":        "string",
						"description": "Optional Swarm board identifier to join for peer-to-peer coordination (up to 15 parallel agents per account profile).",
					},
					"agent_name": map[string]any{
						"type":        "string",
						"description": "Optional agent name in the Swarm roster (e.g. 'retopo', 'rigging', 'qa').",
					},
					"role": map[string]any{
						"type":        "string",
						"description": "Optional short role label displayed in the Swarm Overview panel.",
					},
					"channels": map[string]any{
						"type":        "array",
						"items":       map[string]any{"type": "string"},
						"description": "Optional Swarm channels to subscribe to in addition to 'main'.",
					},
					"profile": map[string]any{
						"type":        "string",
						"description": "Optional account profile ('auto', 'default', '2', '3', '4') for cross-account swarm routing (up to 15 active agents per profile).",
					},
					"external_orchestrator": map[string]any{
						"type":        "boolean",
						"description": "Set true when driven by an external orchestrator (Antigravity, ChatGPT) so all 15 slots per profile are available to workers.",
					},
				},
				"required": []string{"prompt"},
			},
		},
		{
			Name:        "gemini_remote_wait",
			Description: "Wait for a background gemini_remote_run job to finish. Uses adaptive wait (45s when progress changed, up to 75s when idle and returning immediately on new progress, or explicit wait_seconds up to 150s). Returns the final response when done, or status='running' with status_text, live_tool, last_tool, thoughts_tail, and recent_tools.",
			InputSchema: map[string]any{
				"type": "object",
				"properties": map[string]any{
					"job_id": map[string]any{
						"type":        "string",
						"description": "Background job_id returned by gemini_remote_run.",
					},
					"wait_seconds": map[string]any{
						"type":        "integer",
						"minimum":     0,
						"maximum":     150,
						"description": "Optional fixed seconds to block waiting for completion (omit for adaptive 45-75s wait, 0 = status check only, max 150).",
					},
				},
				"required": []string{"job_id"},
			},
		},
		{
			Name:        "gemini_remote_cancel",
			Description: "Cancel an in-progress background gemini_remote_run job.",
			InputSchema: map[string]any{
				"type": "object",
				"properties": map[string]any{
					"job_id": map[string]any{
						"type":        "string",
						"description": "Background job_id to cancel.",
					},
				},
				"required": []string{"job_id"},
			},
		},
		{
			Name:        "gemini_remote_models",
			Description: "List available Gemini models for the logged-in account along with current gemini-remote MCP bridge default settings.",
			InputSchema: map[string]any{
				"type":       "object",
				"properties": map[string]any{},
			},
		},
		{
			Name:        "gemini_remote_status",
			Description: "Inspect current gemini-remote MCP bridge settings, device identity, connected folders, and remote status.",
			InputSchema: map[string]any{
				"type":       "object",
				"properties": map[string]any{},
			},
		},
		{
			Name:        "gemini_remote_devices",
			Description: "List registered remote desktop devices available for gemini_remote_run.",
			InputSchema: map[string]any{
				"type":       "object",
				"properties": map[string]any{},
			},
		},
		{
			Name:        "gemini_remote_usage",
			Description: "Show current Gemini remote/app quota usage including 5-hour session usage, weekly limit, remaining percentage, and reset countdown.",
			InputSchema: map[string]any{
				"type":       "object",
				"properties": map[string]any{},
			},
		},
	}
	return append(defs, swarmToolDefs()...)
}

func bridgeTextResult(text string) bridgeToolCallResult {
	return bridgeToolCallResult{
		Content: []bridgeToolContent{{Type: "text", Text: text}},
	}
}

func bridgeErrorResult(err error) bridgeToolCallResult {
	return bridgeToolCallResult{
		Content: []bridgeToolContent{{Type: "text", Text: err.Error()}},
		IsError: true,
	}
}
