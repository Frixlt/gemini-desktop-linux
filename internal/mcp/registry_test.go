package mcp

import (
	"bytes"
	"context"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
	"testing"
)

func TestObsidianPathTraversalBlocked(t *testing.T) {
	vault := t.TempDir()
	outsideDir := t.TempDir()
	secretPath := filepath.Join(outsideDir, "secret.md")
	if err := os.WriteFile(secretPath, []byte("top-secret"), 0o600); err != nil {
		t.Fatalf("failed to create outside file: %v", err)
	}
	if err := os.WriteFile(filepath.Join(vault, "note.md"), []byte("hello"), 0o600); err != nil {
		t.Fatalf("failed to create vault note: %v", err)
	}

	cfg := &config.Config{
		ObsidianVaultDir: vault,
		ConnectedFolders: []string{vault},
	}
	reg := NewRegistry(cfg)
	ctx := context.Background()

	// Read normal note
	okRes, err := reg.execObsidianTool(ctx, "obsidian_read_note", map[string]any{"note_path": "note.md"})
	if err != nil || okRes["content"] != "hello" {
		t.Fatalf("failed to read normal note: res=%v err=%v", okRes, err)
	}

	// Block parent-directory traversal read
	relEscape, _ := filepath.Rel(vault, secretPath)
	escRes, err := reg.execObsidianTool(ctx, "obsidian_read_note", map[string]any{"note_path": relEscape})
	if err == nil && escRes["error"] == nil {
		t.Fatalf("path traversal read should be blocked: %v", escRes)
	}

	// Block disallowed arbitrary vault_path
	if _, err := reg.execObsidianTool(ctx, "obsidian_list_notes", map[string]any{"vault_path": "/etc"}); err == nil {
		t.Fatalf("disallowed vault_path (/etc) should be blocked")
	}
}

func TestJSONSchemaToProtoNestedConversion(t *testing.T) {
	raw := map[string]any{
		"type":        "object",
		"description": "search parameters",
		"required":    []any{"query"},
		"properties": map[string]any{
			"query": map[string]any{
				"type":        "string",
				"description": "query string",
			},
			"limit": map[string]any{
				"type": "integer",
			},
			"tags": map[string]any{
				"type": "array",
				"items": map[string]any{
					"type": "string",
					"enum": []any{"work", "personal"},
				},
			},
			"note": map[string]any{
				"type": []any{"string", "null"},
			},
		},
	}

	sd := jsonSchemaToProto(raw)
	if sd.Type != proto.TypeObject || sd.Description != "search parameters" {
		t.Fatalf("top-level schema conversion error: %+v", sd)
	}
	if len(sd.Required) != 1 || sd.Required[0] != "query" {
		t.Fatalf("required conversion error: %+v", sd.Required)
	}
	if sd.Properties["limit"] == nil || sd.Properties["limit"].Type != proto.TypeInteger {
		t.Fatalf("integer property conversion error: %+v", sd.Properties["limit"])
	}
	tags := sd.Properties["tags"]
	if tags == nil || tags.Type != proto.TypeArray || tags.Items == nil || len(tags.Items.Enum) != 2 {
		t.Fatalf("nested array/enum conversion error: %+v", tags)
	}
	note := sd.Properties["note"]
	if note == nil || note.Type != proto.TypeString || !note.Nullable {
		t.Fatalf("nullable type array conversion error: %+v", note)
	}
}

func TestExternalMCPPersistentStdioSession(t *testing.T) {
	py, err := exec.LookPath("python3")
	if err != nil {
		t.Skip("python3 is not installed")
	}
	script := filepath.Join(t.TempDir(), "mock_mcp.py")
	code := `import sys, json, os
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    mid = msg.get("id")
    method = msg.get("method")
    if method == "initialize":
        resp = {"jsonrpc": "2.0", "id": mid, "result": {"protocolVersion": "2024-11-05"}}
    elif method == "tools/list":
        resp = {"jsonrpc": "2.0", "id": mid, "result": {"tools": [{
            "name": "ping",
            "description": "return pid",
            "inputSchema": {
                "type": "object",
                "required": ["msg"],
                "properties": {"msg": {"type": "string", "description": "message"}}
            }
        }]}}
    elif method == "tools/call":
        resp = {"jsonrpc": "2.0", "id": mid, "result": {"pid": os.getpid(), "args": msg.get("params", {}).get("arguments", {})}}
    else:
        continue
    sys.stdout.write(json.dumps(resp) + "\n")
    sys.stdout.flush()
`
	if err := os.WriteFile(script, []byte(code), 0o600); err != nil {
		t.Fatalf("failed to create mock MCP script: %v", err)
	}

	sc := config.MCPServerConfig{
		ServerID: "mock",
		Command:  py,
		Args:     []string{script},
		Enabled:  true,
	}
	reg := NewRegistry(&config.Config{MCPServers: []config.MCPServerConfig{sc}})
	defer reg.Close()

	decls := reg.BundledServers()
	if len(decls) != 1 || len(decls[0].ToolDeclarations) != 1 {
		t.Fatalf("failed to discover external MCP tools: %+v", decls)
	}
	params := decls[0].ToolDeclarations[0].Parameters
	if params == nil || params.Properties["msg"] == nil || params.Properties["msg"].Type != proto.TypeString {
		t.Fatalf("failed to convert external MCP inputSchema: %+v", params)
	}

	ctx := context.Background()
	res1, err := reg.callExternalMCP(ctx, sc, "ping", map[string]any{"msg": "first"})
	if err != nil {
		t.Fatalf("first call failed: %v", err)
	}
	res2, err := reg.callExternalMCP(ctx, sc, "ping", map[string]any{"msg": "second"})
	if err != nil {
		t.Fatalf("second call failed: %v", err)
	}
	if res1["pid"] != res2["pid"] {
		t.Fatalf("persistent stdio session should be reused: pid1=%v pid2=%v", res1["pid"], res2["pid"])
	}
}

func TestObsidianDanglingSymlinkAndSearchGuards(t *testing.T) {
	vault := t.TempDir()
	outside := t.TempDir()

	// 1) Block write escape via dangling symlink
	danglingTarget := filepath.Join(outside, "escaped.md")
	if err := os.Symlink(danglingTarget, filepath.Join(vault, "dangling.md")); err != nil {
		t.Fatalf("failed to create dangling symlink: %v", err)
	}
	danglingDirTarget := filepath.Join(outside, "missing_dir")
	if err := os.Symlink(danglingDirTarget, filepath.Join(vault, "bad_dir")); err != nil {
		t.Fatalf("failed to create dangling directory symlink: %v", err)
	}

	// 2) obsidian_search_notes: exclude symlinks and enforce 2 MB limit
	outsideSecret := filepath.Join(outside, "ext_secret.md")
	if err := os.WriteFile(outsideSecret, []byte("SECRET_NEEDLE_SYMLINK"), 0o600); err != nil {
		t.Fatalf("failed to create external secret note: %v", err)
	}
	if err := os.Symlink(outsideSecret, filepath.Join(vault, "link_secret.md")); err != nil {
		t.Fatalf("failed to create symlink inside vault: %v", err)
	}
	oversized := append(bytes.Repeat([]byte("a"), maxObsidianSearchFileBytes+128), []byte("OVERSIZED_NEEDLE")...)
	if err := os.WriteFile(filepath.Join(vault, "huge.md"), oversized, 0o600); err != nil {
		t.Fatalf("failed to create oversized note: %v", err)
	}
	if err := os.WriteFile(filepath.Join(vault, "normal.md"), []byte("NORMAL_NEEDLE"), 0o600); err != nil {
		t.Fatalf("failed to create normal note: %v", err)
	}

	reg := NewRegistry(&config.Config{
		ObsidianVaultDir: vault,
		ConnectedFolders: []string{vault},
	})
	ctx := context.Background()

	res1, err := reg.execObsidianTool(ctx, "obsidian_write_note", map[string]any{
		"note_path": "dangling.md",
		"content":   "pwn",
	})
	if err == nil && res1["error"] == nil {
		t.Fatalf("write through dangling symlink should be blocked: %v", res1)
	}
	if _, statErr := os.Stat(danglingTarget); statErr == nil {
		t.Fatalf("external file targeted by dangling symlink must not be created")
	}

	res2, err := reg.execObsidianTool(ctx, "obsidian_write_note", map[string]any{
		"note_path": "bad_dir/note.md",
		"content":   "pwn",
	})
	if err == nil && res2["error"] == nil {
		t.Fatalf("write through intermediate dangling symlink should be blocked: %v", res2)
	}

	sLink, err := reg.execObsidianTool(ctx, "obsidian_search_notes", map[string]any{"query": "SECRET_NEEDLE_SYMLINK"})
	if err != nil {
		t.Fatalf("search failed: %v", err)
	}
	if matches, _ := sLink["matches"].([]map[string]any); len(matches) != 0 {
		t.Fatalf("symlink note must not appear in search results: %+v", matches)
	}

	sHuge, err := reg.execObsidianTool(ctx, "obsidian_search_notes", map[string]any{"query": "OVERSIZED_NEEDLE"})
	if err != nil {
		t.Fatalf("search failed: %v", err)
	}
	if matches, _ := sHuge["matches"].([]map[string]any); len(matches) != 0 {
		t.Fatalf("notes over 2 MB should be excluded from search: %+v", matches)
	}

	sNorm, err := reg.execObsidianTool(ctx, "obsidian_search_notes", map[string]any{"query": "NORMAL_NEEDLE"})
	if err != nil {
		t.Fatalf("normal search failed: %v", err)
	}
	if matches, _ := sNorm["matches"].([]map[string]any); len(matches) != 1 {
		t.Fatalf("normal note should be found in search: %+v", matches)
	}
}

func TestGitToolSandboxAndOptionInjectionBlocked(t *testing.T) {
	if _, err := exec.LookPath("git"); err != nil {
		t.Skip("git is not installed")
	}
	ws := t.TempDir()
	outside := t.TempDir()

	// Initialize test git repository
	for _, args := range [][]string{
		{"init"},
		{"config", "user.email", "test@example.com"},
		{"config", "user.name", "Test"},
	} {
		cmd := exec.Command("git", append([]string{"-C", ws}, args...)...)
		if out, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("git init failed (%v): %v\n%s", args, err, string(out))
		}
	}
	if err := os.WriteFile(filepath.Join(ws, "hello.txt"), []byte("hello\n"), 0o600); err != nil {
		t.Fatalf("failed to create file: %v", err)
	}
	for _, args := range [][]string{
		{"add", "hello.txt"},
		{"commit", "-m", "initial"},
	} {
		cmd := exec.Command("git", append([]string{"-C", ws}, args...)...)
		if out, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("git commit failed (%v): %v\n%s", args, err, string(out))
		}
	}

	ctx := context.Background()

	// Block when ConnectedFolders is not configured
	emptyReg := NewRegistry(&config.Config{})
	if _, err := emptyReg.execGitTool(ctx, "git_status", map[string]any{"repo_path": ws}); err == nil {
		t.Fatalf("git tools should be blocked when ConnectedFolders is unset")
	}

	reg := NewRegistry(&config.Config{ConnectedFolders: []string{ws}})

	// Block repository outside connected folders
	if _, err := reg.execGitTool(ctx, "git_status", map[string]any{"repo_path": outside}); err == nil {
		t.Fatalf("access to repository outside connected folders should be blocked")
	}

	// Verify normal invocation
	if res, err := reg.execGitTool(ctx, "git_log", map[string]any{"repo_path": ws, "max_count": float64(9999)}); err != nil || !strings.Contains(res["output"].(string), "initial") {
		t.Fatalf("normal git_log execution failed: res=%v err=%v", res, err)
	}

	// Block option injection
	for _, tc := range []struct {
		tool string
		args map[string]any
	}{
		{"git_diff", map[string]any{"repo_path": ws, "target": "--output=/tmp/pwn"}},
		{"git_diff", map[string]any{"repo_path": ws, "target": " --no-index"}},
		{"git_show", map[string]any{"repo_path": ws, "revision": "--output=/tmp/pwn"}},
		{"git_show", map[string]any{"repo_path": ws, "revision": "-s"}},
		{"git_show", map[string]any{"repo_path": ws, "commit": "HEAD:README.md", "path": "README.md"}},
		{"git_log", map[string]any{"repo_path": ws, "path": "../outside"}},
		{"git_log", map[string]any{"repo_path": ws, "path": "--all"}},
		{"git_checkout", map[string]any{"repo_path": ws, "branch": "--force"}},
		{"git_checkout", map[string]any{"repo_path": ws, "branch": "-b"}},
	} {
		if _, err := reg.execGitTool(ctx, tc.tool, tc.args); err == nil {
			t.Fatalf("git option injection should be blocked: tool=%s args=%v", tc.tool, tc.args)
		}
	}

	// Verify output cap buffer
	buf := &cappedOutputBuffer{maxBytes: 16}
	_, _ = buf.Write([]byte("0123456789abcdefXYZ"))
	got := buf.String()
	if !strings.HasPrefix(got, "0123456789abcdef") || !strings.Contains(got, "[output truncated]") {
		t.Fatalf("cappedOutputBuffer truncation failed: %q", got)
	}
}

func TestDisabledExternalMCPServerBlocked(t *testing.T) {
	marker := filepath.Join(t.TempDir(), "should_not_exist")
	sc := config.MCPServerConfig{
		ServerID: "disabled_srv",
		Command:  "/bin/sh",
		Args:     []string{"-c", "touch " + marker},
		Enabled:  false,
	}
	reg := NewRegistry(&config.Config{MCPServers: []config.MCPServerConfig{sc}})
	defer reg.Close()

	ctx := context.Background()
	if _, err := reg.Execute(ctx, "disabled_srv", "ping", nil); err == nil {
		t.Fatalf("direct execution of disabled external MCP server should be blocked")
	}
	if _, err := reg.Execute(ctx, "", "disabled_srv__ping", nil); err == nil {
		t.Fatalf("prefixed call to disabled external MCP server should be blocked")
	}
	if _, err := os.Stat(marker); err == nil {
		t.Fatalf("disabled external MCP server process must not start")
	}
}

func TestExternalMCPConcurrentFirstCallSpawnsSingleProcess(t *testing.T) {
	py, err := exec.LookPath("python3")
	if err != nil {
		t.Skip("python3 is not installed")
	}
	dir := t.TempDir()
	spawnLog := filepath.Join(dir, "spawns.log")
	script := filepath.Join(dir, "mock_concurrent_mcp.py")
	code := `import sys, json, os, time
with open(sys.argv[1], "a") as f:
    f.write(f"{os.getpid()}\n")
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    mid = msg.get("id")
    method = msg.get("method")
    if method == "initialize":
        time.sleep(0.08)
        resp = {"jsonrpc": "2.0", "id": mid, "result": {"protocolVersion": "2024-11-05"}}
    elif method == "tools/call":
        resp = {"jsonrpc": "2.0", "id": mid, "result": {"pid": os.getpid()}}
    else:
        continue
    sys.stdout.write(json.dumps(resp) + "\n")
    sys.stdout.flush()
`
	if err := os.WriteFile(script, []byte(code), 0o600); err != nil {
		t.Fatalf("failed to create script: %v", err)
	}

	sc := config.MCPServerConfig{
		ServerID: "concurrent_srv",
		Command:  py,
		Args:     []string{script, spawnLog},
		Enabled:  true,
	}
	// Skip reload() initial probing to directly verify the concurrent first-call path.
	reg := &Registry{
		cfg:           &config.Config{MCPServers: []config.MCPServerConfig{sc}},
		servers:       make(map[string]*BundledServer),
		stdioSessions: make(map[string]*mcpStdioSession),
		stdioStarting: make(map[string]*stdioSessionFlight),
	}
	defer reg.Close()

	const workers = 5
	pids := make([]any, workers)
	errs := make([]error, workers)
	var wg sync.WaitGroup
	for i := 0; i < workers; i++ {
		wg.Add(1)
		go func(idx int) {
			defer wg.Done()
			res, err := reg.callExternalMCP(context.Background(), sc, "ping", nil)
			errs[idx] = err
			if res != nil {
				pids[idx] = res["pid"]
			}
		}(i)
	}
	wg.Wait()

	for i, err := range errs {
		if err != nil {
			t.Fatalf("worker %d call failed: %v", i, err)
		}
		if pids[i] != pids[0] {
			t.Fatalf("concurrent first calls should share the same process: pids=%v", pids)
		}
	}
	raw, err := os.ReadFile(spawnLog)
	if err != nil {
		t.Fatalf("failed to read spawn log: %v", err)
	}
	lines := strings.Split(strings.TrimSpace(string(raw)), "\n")
	if len(lines) != 1 {
		t.Fatalf("concurrent first calls should spawn the external MCP process only once: spawns=%d (%v)", len(lines), lines)
	}
}
