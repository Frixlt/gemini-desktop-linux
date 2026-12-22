package localapi

import (
	"bytes"
	"encoding/json"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"github.com/sam/gemini-remote-linux/internal/robin"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestHandleBrowserGetAndPatch(t *testing.T) {
	t.Setenv("XDG_CONFIG_HOME", t.TempDir())

	fakeBinDir := t.TempDir()
	zenPath := filepath.Join(fakeBinDir, "zen-browser")
	if err := os.WriteFile(zenPath, []byte("#!/bin/sh\nexit 0\n"), 0o755); err != nil {
		t.Fatalf("failed to create fake zen-browser: %v", err)
	}
	t.Setenv("PATH", fakeBinDir)

	cfg := &config.Config{
		DeviceID:   "TEST-DEV-BROWSER",
		DeviceName: "TestLinux",
	}
	srv := NewServer(cfg, nil, filepath.Join(t.TempDir(), "s.sock"))

	// 1) GET /v1/browser returns defaults and detected browsers
	getReq := httptest.NewRequest(http.MethodGet, "/v1/browser", nil)
	getRec := httptest.NewRecorder()
	srv.httpSrv.Handler.ServeHTTP(getRec, getReq)
	if getRec.Code != http.StatusOK {
		t.Fatalf("GET /v1/browser failed: status=%d body=%s", getRec.Code, getRec.Body.String())
	}
	var initial BrowserSettingsResponse
	if err := json.Unmarshal(getRec.Body.Bytes(), &initial); err != nil {
		t.Fatalf("failed to decode GET /v1/browser response: %v", err)
	}
	if initial.Permission != "always" {
		t.Fatalf("expected default permission always, got %q", initial.Permission)
	}
	if len(initial.DetectedBrowsers) != 5 {
		t.Fatalf("expected 5 known browsers, got %d: %+v", len(initial.DetectedBrowsers), initial.DetectedBrowsers)
	}
	byID := make(map[string]DetectedBrowser, len(initial.DetectedBrowsers))
	for _, b := range initial.DetectedBrowsers {
		byID[b.ID] = b
	}
	if !byID["zen"].Installed || byID["zen"].Binary != "zen-browser" || byID["zen"].Name != "Zen Browser" {
		t.Fatalf("expected zen-browser to be detected as installed: %+v", byID["zen"])
	}
	if byID["chrome"].Installed {
		t.Fatalf("expected chrome not to be installed in isolated PATH: %+v", byID["chrome"])
	}

	// 2) PATCH /v1/browser validates and saves settings
	patchReq := httptest.NewRequest(http.MethodPatch, "/v1/browser", strings.NewReader(`{"preferred_browser":"zen","permission":"ask"}`))
	patchRec := httptest.NewRecorder()
	srv.httpSrv.Handler.ServeHTTP(patchRec, patchReq)
	if patchRec.Code != http.StatusOK {
		t.Fatalf("PATCH /v1/browser failed: status=%d body=%s", patchRec.Code, patchRec.Body.String())
	}
	var updated BrowserSettingsResponse
	if err := json.Unmarshal(patchRec.Body.Bytes(), &updated); err != nil {
		t.Fatalf("failed to decode PATCH /v1/browser response: %v", err)
	}
	if updated.PreferredBrowser != "zen" || updated.Permission != "ask" {
		t.Fatalf("unexpected updated settings: %+v", updated)
	}
	if cfg.GetPreferredBrowser() != "zen" || cfg.GetBrowserPermission() != "ask" {
		t.Fatalf("config not updated: browser=%q perm=%q", cfg.GetPreferredBrowser(), cfg.GetBrowserPermission())
	}

	// Verify saved to disk in temp XDG_CONFIG_HOME
	cfgPath, err := config.ConfigPath()
	if err != nil {
		t.Fatalf("ConfigPath failed: %v", err)
	}
	raw, err := os.ReadFile(cfgPath)
	if err != nil {
		t.Fatalf("failed to read saved config.json: %v", err)
	}
	var persisted config.Config
	if err := json.Unmarshal(raw, &persisted); err != nil {
		t.Fatalf("failed to unmarshal saved config.json: %v", err)
	}
	if persisted.PreferredBrowser != "zen" || persisted.BrowserPermission != "ask" {
		t.Fatalf("settings did not persist to config.json: browser=%q perm=%q", persisted.PreferredBrowser, persisted.BrowserPermission)
	}

	// 3) Invalid permission and invalid preferred_browser return 400
	for _, body := range []string{
		`{"permission":"invalid"}`,
		`{"preferred_browser":"--bad"}`,
		`{"preferred_browser":"zen browser"}`,
	} {
		badReq := httptest.NewRequest(http.MethodPatch, "/v1/browser", strings.NewReader(body))
		badRec := httptest.NewRecorder()
		srv.httpSrv.Handler.ServeHTTP(badRec, badReq)
		if badRec.Code != http.StatusBadRequest {
			t.Fatalf("expected 400 for body %s, got %d (%s)", body, badRec.Code, badRec.Body.String())
		}
	}
}

func buildListTurnsPartialResponse(convID, reqID, callID, toolName string) []byte {
	f8 := proto.NewBuilder()
	f8.AppendString(1, "client")
	f8.AppendString(2, toolName)

	tc := proto.NewBuilder()
	tc.AppendString(5, "Running MCP tool")
	tc.AppendMessage(8, f8.Bytes())
	tc.AppendString(10, callID)

	remy := proto.NewBuilder()
	remy.AppendMessage(1, tc.Bytes())

	st := proto.NewBuilder()
	st.AppendMessage(13, remy.Bytes())

	mr := proto.NewBuilder()
	mr.AppendString(1, "rc_partial_1")
	mr.AppendString(4, "working...")
	mr.AppendInt32(19, proto.CompletenessPartial)

	savedResp := proto.NewBuilder()
	savedResp.AppendMessage(1, mr.Bytes())
	savedResp.AppendMessage(5, st.Bytes())

	ids := proto.NewBuilder()
	ids.AppendString(1, convID)
	ids.AppendString(2, reqID)

	turn := proto.NewBuilder()
	turn.AppendMessage(1, ids.Bytes())
	turn.AppendMessage(4, savedResp.Bytes())

	resp := proto.NewBuilder()
	resp.AppendMessage(1, turn.Bytes())
	return resp.Bytes()
}

func TestHandleListTurnsEnrichesPartialTurnWithoutPolicyBlocked(t *testing.T) {
	raw := buildListTurnsPartialResponse("c_partial_1", "r_1", "cid_live_1", "gemini_remote_run")
	cli := newTestRobinClient(t, roundTripFunc(func(req *http.Request) (*http.Response, error) {
		hdr := make(http.Header)
		hdr.Set("Content-Type", "application/grpc")
		hdr.Set("Grpc-Status", "0")
		return &http.Response{
			StatusCode: http.StatusOK,
			Header:     hdr,
			Body:       io.NopCloser(bytes.NewReader(robin.FrameGRPC(raw))),
		}, nil
	}), nil)

	srv := NewServer(&config.Config{DeviceID: "DEV-PARTIAL"}, cli, filepath.Join(t.TempDir(), "s.sock"))
	ctrl := &fakeRemoteController{
		ch: make(chan robin.ToolExecEvent, 1),
		annotateFn: func(convID string, acts []proto.RemoteToolActivity) {
			for i := range acts {
				acts[i].ToolName = "local-subagent/gemini_remote_run"
				acts[i].Command = `{"server":"local-subagent","tool":"gemini_remote_run","arguments":{"prompt":"go"}}`
				acts[i].Detail = "local-subagent/gemini_remote_run — go"
				acts[i].PolicyBlocked = true // simulate annotator flagging in-flight call
			}
		},
	}
	srv.SetRemoteController(ctrl)

	req := httptest.NewRequest(http.MethodGet, "/v1/conversations/c_partial_1/turns", nil)
	rec := httptest.NewRecorder()
	srv.httpSrv.Handler.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("expected 200, got=%d body=%s", rec.Code, rec.Body.String())
	}

	var out proto.ListConversationTurnsResult
	if err := json.Unmarshal(rec.Body.Bytes(), &out); err != nil {
		t.Fatalf("JSON decode failed: %v", err)
	}
	if len(out.Turns) != 1 || len(out.Turns[0].ToolActivities) != 1 {
		t.Fatalf("unexpected turns response: %+v", out)
	}
	act := out.Turns[0].ToolActivities[0]
	if act.ToolName != "local-subagent/gemini_remote_run" || act.Command == "" || act.Detail == "" {
		t.Fatalf("expected partial turn activity to be enriched: %+v", act)
	}
	if act.PolicyBlocked {
		t.Fatalf("expected PolicyBlocked=false on CompletenessPartial turn: %+v", act)
	}
}
