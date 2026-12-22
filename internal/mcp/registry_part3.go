package mcp

import (
	"bufio"
	"context"
	"encoding/json"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"io"
	"os"
	"os/exec"
	"strings"
	"syscall"
	"time"
)

func (s *mcpStdioSession) closeLocked() {
	if s.closed {
		return
	}
	s.closed = true
	if s.idleTimer != nil {
		s.idleTimer.Stop()
		s.idleTimer = nil
	}
	if s.stdin != nil {
		_ = s.stdin.Close()
	}
	if s.cmd != nil && s.cmd.Process != nil {
		pid := s.cmd.Process.Pid
		if s.serverID == "local-subagent" {
			if pid > 0 {
				_ = syscall.Kill(-pid, syscall.SIGTERM)
			}
			_ = s.cmd.Process.Signal(syscall.SIGTERM)
			waitDone := make(chan struct{})
			go func() {
				_ = s.cmd.Wait()
				close(waitDone)
			}()
			timer := time.NewTimer(mcpStdioSubagentTermGrace)
			select {
			case <-waitDone:
				timer.Stop()
			case <-timer.C:
				if pid > 0 {
					_ = syscall.Kill(-pid, syscall.SIGKILL)
				}
				_ = s.cmd.Process.Kill()
				<-waitDone
			}
		} else {
			if pid > 0 {
				_ = syscall.Kill(-pid, syscall.SIGKILL)
			}
			_ = s.cmd.Process.Kill()
			_ = s.cmd.Wait()
		}
	}
	for id, ch := range s.pending {
		delete(s.pending, id)
		select {
		case ch <- mcpStdioReply{err: io.EOF}:
		default:
		}
	}
}

func (s *mcpStdioSession) idleDuration() time.Duration {
	if s.serverID == "local-subagent" {
		return mcpStdioSubagentIdleTimeout
	}
	return mcpStdioIdleTimeout
}

func (s *mcpStdioSession) resetIdleTimerLocked() {
	if s.idleTimer != nil {
		s.idleTimer.Stop()
		s.idleTimer = nil
	}
	if s.closed || s.inFlight > 0 {
		return
	}
	s.idleTimer = time.AfterFunc(s.idleDuration(), func() {
		s.mu.Lock()
		if s.closed || s.inFlight > 0 {
			s.mu.Unlock()
			return
		}
		s.mu.Unlock()
		if s.onIdle != nil {
			s.onIdle(s)
		}
		s.close()
	})
}

func (s *mcpStdioSession) sendMessage(id int64, method string, params map[string]any) error {
	payload := map[string]any{
		"jsonrpc": "2.0",
		"method":  method,
		"params":  params,
	}
	if id > 0 {
		payload["id"] = id
	}
	b, err := json.Marshal(payload)
	if err != nil {
		return err
	}
	b = append(b, '\n')
	s.writeMu.Lock()
	defer s.writeMu.Unlock()
	_, err = s.stdin.Write(b)
	return err
}

func readLineLimited(r *bufio.Reader, maxBytes int) ([]byte, error) {
	var buf []byte
	for {
		frag, err := r.ReadSlice('\n')
		if len(buf)+len(frag) > maxBytes {
			return nil, fmt.Errorf("external MCP response line exceeded maximum size (%d bytes)", maxBytes)
		}
		buf = append(buf, frag...)
		if err == nil {
			return buf, nil
		}
		if err == bufio.ErrBufferFull {
			continue
		}
		return nil, err
	}
}

func (s *mcpStdioSession) call(ctx context.Context, reqID int64, method string, params map[string]any) (map[string]any, map[string]any, error) {
	ch := make(chan mcpStdioReply, 1)

	s.mu.Lock()
	if s.closed {
		s.mu.Unlock()
		return nil, nil, io.EOF
	}
	if s.idleTimer != nil {
		s.idleTimer.Stop()
		s.idleTimer = nil
	}
	if s.pending == nil {
		s.pending = make(map[int64]chan mcpStdioReply)
	}
	s.pending[reqID] = ch
	s.inFlight++
	s.mu.Unlock()

	defer func() {
		s.mu.Lock()
		delete(s.pending, reqID)
		if s.inFlight > 0 {
			s.inFlight--
		}
		s.resetIdleTimerLocked()
		s.mu.Unlock()
	}()

	if err := s.sendMessage(reqID, method, params); err != nil {
		s.close()
		return nil, nil, err
	}

	select {
	case rep := <-ch:
		return rep.result, rep.rpcErr, rep.err
	case <-ctx.Done():
		if s.serverID == "local-subagent" {
			// local-subagent keeps multiple background jobs in memory, so do not kill the process on a single request cancel.
			_ = s.sendMessage(0, "notifications/cancelled", map[string]any{
				"requestId": reqID,
				"reason":    ctx.Err().Error(),
			})
		} else {
			// For regular external MCP servers, kill the process group so blocked grandchild processes are reaped too.
			s.close()
		}
		return nil, nil, ctx.Err()
	}
}

func jsonSchemaToProto(m map[string]any) *proto.SchemaDef {
	if len(m) == 0 {
		return &proto.SchemaDef{Type: proto.TypeObject}
	}
	sd := &proto.SchemaDef{}
	typeStr, _ := m["type"].(string)
	if typeStr == "" {
		// Also supports JSON Schema 2020-12 style type arrays such as ["string", "null"].
		if arr, ok := m["type"].([]any); ok {
			for _, v := range arr {
				s, _ := v.(string)
				if s == "null" {
					sd.Nullable = true
				} else if typeStr == "" && s != "" {
					typeStr = s
				}
			}
		}
	}
	switch strings.ToLower(strings.TrimSpace(typeStr)) {
	case "string":
		sd.Type = proto.TypeString
	case "integer":
		sd.Type = proto.TypeInteger
	case "number":
		sd.Type = proto.TypeNumber
	case "boolean":
		sd.Type = proto.TypeBoolean
	case "array":
		sd.Type = proto.TypeArray
	case "object":
		sd.Type = proto.TypeObject
	default:
		if _, hasProps := m["properties"]; hasProps {
			sd.Type = proto.TypeObject
		} else {
			sd.Type = proto.TypeUnspecified
		}
	}
	if desc, ok := m["description"].(string); ok {
		sd.Description = desc
	}
	if nullable, ok := m["nullable"].(bool); ok && nullable {
		sd.Nullable = true
	}
	if enumAny, ok := m["enum"].([]any); ok {
		for _, v := range enumAny {
			if s, ok := v.(string); ok {
				sd.Enum = append(sd.Enum, s)
			} else if v != nil {
				sd.Enum = append(sd.Enum, fmt.Sprint(v))
			}
		}
	}
	if itemsMap, ok := m["items"].(map[string]any); ok {
		sd.Items = jsonSchemaToProto(itemsMap)
	}
	if propsMap, ok := m["properties"].(map[string]any); ok && len(propsMap) > 0 {
		sd.Properties = make(map[string]*proto.SchemaDef, len(propsMap))
		for k, v := range propsMap {
			if vm, ok := v.(map[string]any); ok {
				sd.Properties[k] = jsonSchemaToProto(vm)
			}
		}
	}
	if reqAny, ok := m["required"].([]any); ok {
		for _, v := range reqAny {
			if s, ok := v.(string); ok && s != "" {
				sd.Required = append(sd.Required, s)
			}
		}
	}
	return sd
}

func (r *Registry) probeExternalMCPTools(sc config.MCPServerConfig) []proto.FunctionDecl {
	if sc.Command == "" {
		return nil
	}
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	resp, err := r.runStdioRPC(ctx, sc, "tools/list", map[string]any{})
	if err != nil {
		return nil
	}
	toolsAny, _ := resp["tools"].([]any)
	var out []proto.FunctionDecl
	for _, t := range toolsAny {
		tm, ok := t.(map[string]any)
		if !ok {
			continue
		}
		name, _ := tm["name"].(string)
		desc, _ := tm["description"].(string)
		if name != "" {
			var params *proto.SchemaDef
			if schemaMap, ok := tm["inputSchema"].(map[string]any); ok {
				params = jsonSchemaToProto(schemaMap)
			} else {
				params = &proto.SchemaDef{Type: proto.TypeObject}
			}
			out = append(out, proto.FunctionDecl{
				Name:        name,
				Description: desc,
				Parameters:  params,
			})
		}
	}
	return out
}

func (r *Registry) callExternalMCP(ctx context.Context, sc config.MCPServerConfig, toolName string, args map[string]any) (map[string]any, error) {
	return r.runStdioRPC(ctx, sc, "tools/call", map[string]any{
		"name":      toolName,
		"arguments": args,
	})
}

func (r *Registry) evictStdioSession(serverID string, target *mcpStdioSession) {
	r.stdioMu.Lock()
	if cur, ok := r.stdioSessions[serverID]; ok && (target == nil || cur == target) {
		delete(r.stdioSessions, serverID)
	}
	r.stdioMu.Unlock()
}

func (r *Registry) startStdioSession(ctx context.Context, serverKey string, sc config.MCPServerConfig) (*mcpStdioSession, error) {
	cmd := exec.Command(sc.Command, sc.Args...)
	cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
	cmd.Env = os.Environ()
	for k, v := range sc.Env {
		cmd.Env = append(cmd.Env, fmt.Sprintf("%s=%s", k, v))
	}
	stdin, err := cmd.StdinPipe()
	if err != nil {
		return nil, err
	}
	stdout, err := cmd.StdoutPipe()
	if err != nil {
		_ = stdin.Close()
		return nil, err
	}
	if err := cmd.Start(); err != nil {
		_ = stdin.Close()
		return nil, err
	}

	sess := &mcpStdioSession{
		serverID: serverKey,
		cmd:      cmd,
		stdin:    stdin,
		reader:   bufio.NewReader(stdout),
		pending:  make(map[int64]chan mcpStdioReply),
		onIdle: func(s *mcpStdioSession) {
			r.evictStdioSession(serverKey, s)
		},
	}
	sess.startReader()

	// MCP initialize handshake and JSON-RPC error validation.
	_, initErr, err := sess.call(ctx, 1, "initialize", map[string]any{
		"protocolVersion": "2024-11-05",
		"capabilities":    map[string]any{},
		"clientInfo":      map[string]any{"name": "gemini-remote-linux", "version": "1.0.0"},
	})
	if err != nil {
		sess.close()
		return nil, fmt.Errorf("MCP initialize failed: %w", err)
	}
	if initErr != nil {
		sess.close()
		return nil, fmt.Errorf("MCP initialize error: %v", initErr)
	}
	if err := sess.sendMessage(0, "notifications/initialized", map[string]any{}); err != nil {
		sess.close()
		return nil, err
	}
	return sess, nil
}

func (r *Registry) getOrCreateStdioSession(ctx context.Context, sc config.MCPServerConfig) (*mcpStdioSession, error) {
	serverKey := sc.ServerID
	if serverKey == "" {
		serverKey = sc.Command
	}

	for {
		r.stdioMu.Lock()
		if r.stdioSessions == nil {
			r.stdioSessions = make(map[string]*mcpStdioSession)
		}
		if existing, ok := r.stdioSessions[serverKey]; ok {
			r.stdioMu.Unlock()
			return existing, nil
		}
		if fl, ok := r.stdioStarting[serverKey]; ok {
			r.stdioMu.Unlock()
			select {
			case <-fl.done:
				if fl.err != nil {
					return nil, fl.err
				}
				if fl.sess != nil {
					return fl.sess, nil
				}
				continue
			case <-ctx.Done():
				return nil, ctx.Err()
			}
		}
		if r.stdioStarting == nil {
			r.stdioStarting = make(map[string]*stdioSessionFlight)
		}
		initCtx, initCancel := context.WithTimeout(context.Background(), 15*time.Second)
		startGen := r.closeGen
		fl := &stdioSessionFlight{
			done:   make(chan struct{}),
			cancel: initCancel,
		}
		r.stdioStarting[serverKey] = fl
		r.stdioMu.Unlock()

		// Initialize in a single goroutine to prevent duplicate process spawns on concurrent first calls.
		go func() {
			defer initCancel()
			sess, err := r.startStdioSession(initCtx, serverKey, sc)
			r.stdioMu.Lock()
			if err == nil {
				if r.closeGen != startGen {
					delete(r.stdioStarting, serverKey)
					r.stdioMu.Unlock()
					sess.close()
					fl.err = fmt.Errorf("MCP registry has been closed")
					close(fl.done)
					return
				}
				r.stdioSessions[serverKey] = sess
			}
			fl.sess = sess
			fl.err = err
			delete(r.stdioStarting, serverKey)
			r.stdioMu.Unlock()
			close(fl.done)
		}()

		select {
		case <-fl.done:
			if fl.err != nil {
				return nil, fl.err
			}
			return fl.sess, nil
		case <-ctx.Done():
			return nil, ctx.Err()
		}
	}
}
