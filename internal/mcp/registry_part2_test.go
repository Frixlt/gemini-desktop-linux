package mcp

import (
	"bufio"
	"bytes"
	"context"
	"github.com/sam/gemini-remote-linux/internal/config"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"syscall"
	"testing"
	"time"
)

func TestExternalMCPProcessGroupKillAndLineLimit(t *testing.T) {
	// 1) Verify readLineLimited size cap
	over := bytes.Repeat([]byte("a"), 128)
	if _, err := readLineLimited(bufio.NewReader(bytes.NewReader(over)), 64); err == nil {
		t.Fatal("line exceeding max size should return an error")
	}
	okLine, err := readLineLimited(bufio.NewReader(strings.NewReader("{\"id\":1}\n")), 64)
	if err != nil || string(okLine) != "{\"id\":1}\n" {
		t.Fatalf("failed to read normal line: line=%q err=%v", string(okLine), err)
	}

	// 2) Verify external MCP session shutdown kills grandchild processes via process group
	py, err := exec.LookPath("python3")
	if err != nil {
		t.Skip("python3 is not installed")
	}
	dir := t.TempDir()
	childPIDFile := filepath.Join(dir, "grandchild.pid")
	script := filepath.Join(dir, "mock_pgid_mcp.py")
	code := `import sys, json, subprocess
p = subprocess.Popen(["sleep", "60"])
with open(sys.argv[1], "w") as f:
    f.write(str(p.pid))
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    mid = msg.get("id")
    if msg.get("method") == "initialize":
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": mid, "result": {}}) + "\n")
        sys.stdout.flush()
    elif msg.get("method") == "tools/call":
        # Wait without responding to trigger the cancellation path.
        import time
        time.sleep(30)
`
	if err := os.WriteFile(script, []byte(code), 0o600); err != nil {
		t.Fatalf("failed to create script: %v", err)
	}
	sc := config.MCPServerConfig{
		ServerID: "pgid_srv",
		Command:  py,
		Args:     []string{script, childPIDFile},
		Enabled:  true,
	}
	reg := &Registry{
		cfg:           &config.Config{MCPServers: []config.MCPServerConfig{sc}},
		servers:       make(map[string]*BundledServer),
		stdioSessions: make(map[string]*mcpStdioSession),
		stdioStarting: make(map[string]*stdioSessionFlight),
	}
	defer reg.Close()

	callCtx, cancel := context.WithTimeout(context.Background(), 200*time.Millisecond)
	defer cancel()
	_, callErr := reg.callExternalMCP(callCtx, sc, "hang", nil)
	if callErr == nil {
		t.Fatal("timed-out external MCP call should return an error")
	}

	rawPID, err := os.ReadFile(childPIDFile)
	if err != nil {
		t.Fatalf("failed to read grandchild PID file: %v", err)
	}
	childPID, err := strconv.Atoi(strings.TrimSpace(string(rawPID)))
	if err != nil || childPID <= 0 {
		t.Fatalf("invalid grandchild PID: %q", string(rawPID))
	}
	deadline := time.Now().Add(2 * time.Second)
	for {
		if err := syscall.Kill(childPID, 0); err != nil {
			break
		}
		if time.Now().After(deadline) {
			_ = syscall.Kill(childPID, syscall.SIGKILL)
			t.Fatalf("grandchild process (pid=%d) is still alive after external MCP cancel", childPID)
		}
		time.Sleep(25 * time.Millisecond)
	}
}

func TestRegistryReloadDoesNotHoldLockDuringProbe(t *testing.T) {
	dir := t.TempDir()
	startedFile := filepath.Join(dir, "probe_started")
	script := filepath.Join(dir, "slow_mcp.sh")
	body := "#!/bin/sh\necho started > " + startedFile + "\nsleep 0.4\n"
	if err := os.WriteFile(script, []byte(body), 0o755); err != nil {
		t.Fatalf("failed to write script: %v", err)
	}

	reg := &Registry{
		cfg: &config.Config{
			MCPServers: []config.MCPServerConfig{
				{
					ServerID: "slow-ext",
					Command:  script,
					Enabled:  true,
				},
			},
		},
		servers: map[string]*BundledServer{
			"git": {ServerID: "git", DisplayName: "Git", Enabled: true},
		},
		stdioSessions: make(map[string]*mcpStdioSession),
		stdioStarting: make(map[string]*stdioSessionFlight),
	}
	defer reg.Close()

	done := make(chan struct{})
	go func() {
		defer close(done)
		reg.reload()
	}()

	// Wait until the slow external probe subprocess has started.
	deadline := time.Now().Add(2 * time.Second)
	for {
		if _, err := os.Stat(startedFile); err == nil {
			break
		}
		if time.Now().After(deadline) {
			t.Fatal("slow probe did not start in time")
		}
		time.Sleep(10 * time.Millisecond)
	}

	// BundledServers() must not block waiting for the 400ms external probe.
	start := time.Now()
	servers := reg.BundledServers()
	elapsed := time.Since(start)
	if elapsed > 150*time.Millisecond {
		t.Fatalf("BundledServers blocked during reload probe: elapsed=%v", elapsed)
	}
	if len(servers) == 0 {
		t.Fatal("expected existing servers to remain visible during reload probe")
	}

	<-done
}

func TestLocalSubagentCloseSendsSIGTERMWithGrace(t *testing.T) {
	dir := t.TempDir()
	readyFile := filepath.Join(dir, "ready")
	cleanupFile := filepath.Join(dir, "sigterm_cleaned")
	script := filepath.Join(dir, "subagent.sh")
	body := "#!/bin/sh\n" +
		"trap 'echo cleaned > " + cleanupFile + "; exit 0' TERM\n" +
		"echo ready > " + readyFile + "\n" +
		"while true; do sleep 0.05; done\n"
	if err := os.WriteFile(script, []byte(body), 0o755); err != nil {
		t.Fatalf("failed to write script: %v", err)
	}

	cmd := exec.Command(script)
	cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
	stdin, err := cmd.StdinPipe()
	if err != nil {
		t.Fatalf("stdin pipe failed: %v", err)
	}
	if err := cmd.Start(); err != nil {
		t.Fatalf("start failed: %v", err)
	}

	deadline := time.Now().Add(2 * time.Second)
	for {
		if _, err := os.Stat(readyFile); err == nil {
			break
		}
		if time.Now().After(deadline) {
			_ = cmd.Process.Kill()
			_ = cmd.Wait()
			t.Fatal("subagent script did not become ready in time")
		}
		time.Sleep(10 * time.Millisecond)
	}

	sess := &mcpStdioSession{
		serverID: "local-subagent",
		cmd:      cmd,
		stdin:    stdin,
		pending:  make(map[int64]chan mcpStdioReply),
	}
	sess.close()

	data, err := os.ReadFile(cleanupFile)
	if err != nil {
		t.Fatalf("expected SIGTERM cleanup marker file to be written before SIGKILL: %v", err)
	}
	if strings.TrimSpace(string(data)) != "cleaned" {
		t.Fatalf("unexpected cleanup file contents: %q", string(data))
	}
}
