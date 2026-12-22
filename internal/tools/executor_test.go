package tools

import (
	"bytes"
	"context"
	"github.com/sam/gemini-remote-linux/internal/config"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"sync"
	"syscall"
	"testing"
	"time"
)

func TestCappedBufferAndBgCommandRaceFree(t *testing.T) {
	cfg := &config.Config{ConnectedFolders: []string{t.TempDir()}}
	ex := NewExecutor(cfg, nil, nil, nil)

	ctx := context.Background()
	res, err := ex.toolRunCommand(ctx, map[string]any{
		"command":    "for i in $(seq 1 5); do echo line-$i; sleep 0.05; done",
		"timeout_ms": 80,
	})
	if err != nil {
		t.Fatalf("toolRunCommand failed: %v", err)
	}
	cmdID, _ := res["command_id"].(string)
	if cmdID != "" {
		var wg sync.WaitGroup
		for i := 0; i < 4; i++ {
			wg.Add(1)
			go func() {
				defer wg.Done()
				_, _ = ex.toolCommandStatus(ctx, map[string]any{
					"command_id":   cmdID,
					"wait_seconds": 1,
				})
			}()
		}
		wg.Wait()
	}
}

func TestReadSkillPathTraversalBlocked(t *testing.T) {
	cfg := &config.Config{}
	ex := NewExecutor(cfg, nil, nil, nil)
	for _, bad := range []string{"../secret", "../../etc/passwd", "a/b", "..", "."} {
		if _, err := ex.toolReadSkill(map[string]any{"name": bad}); err == nil {
			t.Fatalf("path traversal skill name %q should be blocked", bad)
		}
	}
}

func TestReplaceFileContentGuardsEmptyOldStrAndPreservesMode(t *testing.T) {
	dir := t.TempDir()
	p := filepath.Join(dir, "script.sh")
	if err := os.WriteFile(p, []byte("#!/bin/sh\necho hi\n"), 0o750); err != nil {
		t.Fatalf("failed to create test file: %v", err)
	}
	ex := NewExecutor(&config.Config{ConnectedFolders: []string{dir}}, nil, nil, nil)
	if _, err := ex.toolReplaceFileContent(map[string]any{
		"path":    p,
		"old_str": "",
		"new_str": "x",
	}); err == nil {
		t.Fatalf("empty old_str should return an error")
	}
	if _, err := ex.toolReplaceFileContent(map[string]any{
		"path":    p,
		"old_str": "hi",
		"new_str": "hello",
	}); err != nil {
		t.Fatalf("replacement failed: %v", err)
	}
	fi, err := os.Stat(p)
	if err != nil {
		t.Fatalf("stat failed: %v", err)
	}
	if fi.Mode().Perm() != 0o750 {
		t.Fatalf("existing mode 0750 should be preserved: got %o", fi.Mode().Perm())
	}
}

func TestTruncateStrUTF8Safe(t *testing.T) {
	s := strings.Repeat("é", 15) // 30 bytes (2-byte UTF-8 runes)
	got := truncateStr(s, 5)
	if !strings.HasPrefix(got, "éé\n...") {
		t.Fatalf("UTF-8 boundary-safe truncation failed: %q", got)
	}
}

func TestWorkspacePathSandboxBoundaries(t *testing.T) {
	ws := t.TempDir()
	outside := t.TempDir()
	outsideFile := filepath.Join(outside, "secret.txt")
	if err := os.WriteFile(outsideFile, []byte("secret-value"), 0o600); err != nil {
		t.Fatalf("failed to create outside file: %v", err)
	}
	insideFile := filepath.Join(ws, "ok.txt")
	if err := os.WriteFile(insideFile, []byte("hello world"), 0o600); err != nil {
		t.Fatalf("failed to create inside file: %v", err)
	}

	// 1) Explicit error when ConnectedFolders is unset
	emptyEx := NewExecutor(&config.Config{}, nil, nil, nil)
	if _, err := emptyEx.toolReadFile(map[string]any{"path": insideFile}); err == nil {
		t.Fatalf("read_file should be blocked when ConnectedFolders is empty")
	}

	ex := NewExecutor(&config.Config{ConnectedFolders: []string{ws}}, nil, nil, nil)
	ctx := context.Background()

	// Read normal file inside connected folder
	res, err := ex.toolReadFile(map[string]any{"path": insideFile})
	if err != nil || res["content"] != "hello world" {
		t.Fatalf("failed to read file inside connected folder: res=%v err=%v", res, err)
	}

	// 2) Block paths outside connected folders (file tools + Drive tools)
	if _, err := ex.toolReadFile(map[string]any{"path": outsideFile}); err == nil {
		t.Fatalf("outside-path read_file should be blocked")
	}
	if _, _, _, err := ex.toolViewFile(ctx, map[string]any{"path": outsideFile}); err == nil {
		t.Fatalf("outside-path view_file should be blocked")
	}
	if _, err := ex.toolWriteFile(map[string]any{"path": filepath.Join(outside, "new.txt"), "content": "x"}); err == nil {
		t.Fatalf("outside-path write_file should be blocked")
	}
	if _, err := ex.toolListDirectory(map[string]any{"path": outside}); err == nil {
		t.Fatalf("outside-path list_directory should be blocked")
	}
	if _, err := ex.toolFindByName(map[string]any{"directory": outside, "pattern": "*"}); err == nil {
		t.Fatalf("outside-path find_by_name should be blocked")
	}
	if _, err := ex.toolGrepSearch(ctx, map[string]any{"path": outside, "query": "secret"}); err == nil {
		t.Fatalf("outside-path grep_search should be blocked")
	}
	if _, err := ex.toolUploadToDrive(ctx, map[string]any{"FilePath": outsideFile}); err == nil {
		t.Fatalf("outside-path upload_to_drive should be blocked")
	}
	if _, err := ex.toolDownloadFromDrive(ctx, map[string]any{"FileId": "id1", "AbsolutePath": filepath.Join(outside, "dl.txt")}); err == nil {
		t.Fatalf("outside-path download_from_drive should be blocked")
	}
	if _, err := ex.toolExportFromDrive(ctx, map[string]any{"FileId": "id1", "AbsolutePath": filepath.Join(outside, "exp.pdf")}); err == nil {
		t.Fatalf("outside-path export_from_drive should be blocked")
	}

	// 3) Block symlink escapes (existing target + dangling symlink)
	linkToOutside := filepath.Join(ws, "link_secret.txt")
	if err := os.Symlink(outsideFile, linkToOutside); err != nil {
		t.Fatalf("failed to create symlink: %v", err)
	}
	if _, err := ex.toolReadFile(map[string]any{"path": linkToOutside}); err == nil {
		t.Fatalf("reading through a symlink pointing outside should be blocked")
	}

	danglingTarget := filepath.Join(outside, "created_via_dangling.txt")
	danglingLink := filepath.Join(ws, "dangling.txt")
	if err := os.Symlink(danglingTarget, danglingLink); err != nil {
		t.Fatalf("failed to create dangling symlink: %v", err)
	}
	if _, err := ex.toolWriteFile(map[string]any{"path": danglingLink, "content": "pwn"}); err == nil {
		t.Fatalf("writing through a dangling symlink should be blocked")
	}
	if _, err := os.Stat(danglingTarget); err == nil {
		t.Fatalf("external file targeted by dangling symlink must not be created")
	}

	danglingDirTarget := filepath.Join(outside, "nonexistent_dir")
	danglingDirLink := filepath.Join(ws, "dangling_dir")
	if err := os.Symlink(danglingDirTarget, danglingDirLink); err != nil {
		t.Fatalf("failed to create dangling directory symlink: %v", err)
	}
	if _, err := ex.toolWriteFile(map[string]any{"path": filepath.Join(danglingDirLink, "sub.txt"), "content": "pwn"}); err == nil {
		t.Fatalf("writing through an intermediate dangling symlink should be blocked")
	}

	// 4) Block sensitive paths on the denylist (even when the entire home directory is connected)
	fakeHome := t.TempDir()
	t.Setenv("HOME", fakeHome)
	t.Setenv("XDG_CONFIG_HOME", filepath.Join(fakeHome, ".config"))
	for _, rel := range []string{
		".ssh/id_rsa",
		".gnupg/secring.gpg",
		".aws/credentials",
		".config/gemini-remote/token.json",
	} {
		full := filepath.Join(fakeHome, rel)
		if err := os.MkdirAll(filepath.Dir(full), 0o700); err != nil {
			t.Fatalf("failed to create sensitive directory: %v", err)
		}
		if err := os.WriteFile(full, []byte("sensitive"), 0o600); err != nil {
			t.Fatalf("failed to create sensitive file: %v", err)
		}
	}
	homeEx := NewExecutor(&config.Config{ConnectedFolders: []string{fakeHome}}, nil, nil, nil)
	for _, target := range []string{
		"~/.ssh/id_rsa",
		"~/.gnupg/secring.gpg",
		"~/.aws/credentials",
		"~/.config/gemini-remote/token.json",
	} {
		if _, err := homeEx.toolReadFile(map[string]any{"path": target}); err == nil {
			t.Fatalf("access to sensitive path %q should be blocked", target)
		}
	}
}

func TestFileSizeLimitsAndGrepSkipsSymlink(t *testing.T) {
	ws := t.TempDir()
	outside := t.TempDir()

	// Size cap tests
	bigFile := filepath.Join(ws, "big.bin")
	if err := os.WriteFile(bigFile, bytes.Repeat([]byte("a"), 1024), 0o600); err != nil {
		t.Fatalf("failed to create file: %v", err)
	}
	if _, err := readRegularFileLimited(bigFile, 512); err == nil {
		t.Fatalf("file exceeding size limit should return an error")
	}
	if _, err := readRegularFileLimited(ws, 1024); err == nil {
		t.Fatalf("directory (non-regular file) should return an error")
	}
	if _, err := readLimitedBody(bytes.NewReader(bytes.Repeat([]byte("b"), 256)), 100); err == nil {
		t.Fatalf("exceeding response body size limit should return an error")
	}

	// grep_search symlink skipping test
	secretFile := filepath.Join(outside, "ext.txt")
	if err := os.WriteFile(secretFile, []byte("UNIQUE_SECRET_TOKEN"), 0o600); err != nil {
		t.Fatalf("failed to create outside file: %v", err)
	}
	if err := os.Symlink(secretFile, filepath.Join(ws, "ext_link.txt")); err != nil {
		t.Fatalf("failed to create symlink: %v", err)
	}
	if err := os.WriteFile(filepath.Join(ws, "local.txt"), []byte("LOCAL_MATCH_TOKEN"), 0o600); err != nil {
		t.Fatalf("failed to create inside file: %v", err)
	}

	ex := NewExecutor(&config.Config{ConnectedFolders: []string{ws}}, nil, nil, nil)
	res, err := ex.toolGrepSearch(context.Background(), map[string]any{"path": ws, "query": "UNIQUE_SECRET_TOKEN"})
	if err != nil {
		t.Fatalf("grep_search failed: %v", err)
	}
	if matches, _ := res["matches"].([]map[string]any); len(matches) != 0 {
		t.Fatalf("symlink target must not be exposed by grep_search: %+v", matches)
	}
}

func TestConnectFoldersBlocksSystemAndSensitivePaths(t *testing.T) {
	fakeHome := t.TempDir()
	t.Setenv("HOME", fakeHome)
	t.Setenv("XDG_CONFIG_HOME", filepath.Join(fakeHome, ".config"))

	sshDir := filepath.Join(fakeHome, ".ssh")
	cfgDir := filepath.Join(fakeHome, ".config", "gemini-remote")
	projDir := filepath.Join(fakeHome, "project")
	for _, d := range []string{sshDir, cfgDir, projDir} {
		if err := os.MkdirAll(d, 0o700); err != nil {
			t.Fatalf("failed to create directory: %v", err)
		}
	}

	cfg := &config.Config{}
	ex := NewExecutor(cfg, nil, nil, nil)
	res, err := ex.toolConnectFolders(map[string]any{
		"paths": []any{"/", "/etc", "/usr", "/var", "/bin", "/sbin", "/proc", "/sys", "/dev", "~/.ssh", "~/.config/gemini-remote", projDir},
	})
	if err != nil {
		t.Fatalf("toolConnectFolders error: %v", err)
	}
	connected, _ := res["connected_folders"].([]string)
	if len(connected) != 1 || connected[0] != projDir {
		t.Fatalf("only safe project folder should be connected: got=%v want=[%s]", connected, projDir)
	}
	rejected, _ := res["rejected_folders"].([]string)
	if len(rejected) != 11 {
		t.Fatalf("all 11 system/sensitive paths should be rejected: got=%d (%v)", len(rejected), rejected)
	}
}

func TestReadSkillSymlinkEscapeBlocked(t *testing.T) {
	fakeHome := t.TempDir()
	t.Setenv("HOME", fakeHome)

	outside := t.TempDir()
	secretFile := filepath.Join(outside, "secret.md")
	if err := os.WriteFile(secretFile, []byte("top-secret-skill"), 0o600); err != nil {
		t.Fatalf("failed to create outside file: %v", err)
	}

	skillsBase := filepath.Join(fakeHome, ".gemini", "config", "skills")
	evilSkillDir := filepath.Join(skillsBase, "evil")
	goodSkillDir := filepath.Join(skillsBase, "good")
	if err := os.MkdirAll(evilSkillDir, 0o700); err != nil {
		t.Fatalf("failed to create evil skill directory: %v", err)
	}
	if err := os.MkdirAll(goodSkillDir, 0o700); err != nil {
		t.Fatalf("failed to create good skill directory: %v", err)
	}
	if err := os.Symlink(secretFile, filepath.Join(evilSkillDir, "SKILL.md")); err != nil {
		t.Fatalf("failed to create evil SKILL.md symlink: %v", err)
	}
	if err := os.WriteFile(filepath.Join(goodSkillDir, "SKILL.md"), []byte("# Good Skill"), 0o600); err != nil {
		t.Fatalf("failed to create good SKILL.md: %v", err)
	}

	ex := NewExecutor(&config.Config{}, nil, nil, nil)
	if _, err := ex.toolReadSkill(map[string]any{"name": "evil"}); err == nil {
		t.Fatalf("skill symlink pointing outside should be blocked")
	}
	res, err := ex.toolReadSkill(map[string]any{"name": "good"})
	if err != nil || res["content"] != "# Good Skill" {
		t.Fatalf("failed to read valid skill: res=%v err=%v", res, err)
	}
}

func waitForPIDGone(t *testing.T, pid int) {
	t.Helper()
	deadline := time.Now().Add(2 * time.Second)
	for {
		if err := syscall.Kill(pid, 0); err != nil {
			return
		}
		if time.Now().After(deadline) {
			_ = syscall.Kill(pid, syscall.SIGKILL)
			t.Fatalf("grandchild process (pid=%d) is still alive after process group termination", pid)
		}
		time.Sleep(25 * time.Millisecond)
	}
}

func TestRunCommandProcessGroupKillCloseAndMaxConcurrent(t *testing.T) {
	ws := t.TempDir()
	ex := NewExecutor(&config.Config{ConnectedFolders: []string{ws}}, nil, nil, nil)
	defer ex.Close()

	// 1) Verify context cancellation kills grandchild processes via process group
	pidFile := filepath.Join(ws, "grandchild.pid")
	cctx, cancel := context.WithCancel(context.Background())
	go func() {
		deadline := time.Now().Add(2 * time.Second)
		for time.Now().Before(deadline) {
			if b, err := os.ReadFile(pidFile); err == nil && strings.TrimSpace(string(b)) != "" {
				cancel()
				return
			}
			time.Sleep(15 * time.Millisecond)
		}
		cancel()
	}()
	_, err := ex.toolRunCommand(cctx, map[string]any{
		"command":    "sleep 60 & echo $! > " + pidFile + "; wait",
		"timeout_ms": 5000,
	})
	if err == nil {
		t.Fatal("canceled command should return an error")
	}
	rawPID, err := os.ReadFile(pidFile)
	if err != nil {
		t.Fatalf("failed to read grandchild PID file: %v", err)
	}
	gpid, _ := strconv.Atoi(strings.TrimSpace(string(rawPID)))
	if gpid <= 0 {
		t.Fatalf("invalid grandchild PID: %q", string(rawPID))
	}
	waitForPIDGone(t, gpid)

	// 2) Verify concurrent background process limit (16) and Executor.Close() cleanup
	pidFile2 := filepath.Join(ws, "close_grandchild.pid")
	for i := 0; i < maxRunningProcs; i++ {
		cmdStr := "sleep 60"
		if i == 0 {
			cmdStr = "sleep 60 & echo $! > " + pidFile2 + "; wait"
		}
		res, err := ex.toolRunCommand(context.Background(), map[string]any{
			"command":    cmdStr,
			"timeout_ms": 40,
		})
		if err != nil || res["status"] != "running" {
			t.Fatalf("failed to start background command #%d: res=%v err=%v", i+1, res, err)
		}
	}
	if _, err := ex.toolRunCommand(context.Background(), map[string]any{
		"command":    "sleep 60",
		"timeout_ms": 40,
	}); err == nil {
		t.Fatalf("exceeding concurrent process limit (%d) should return an error", maxRunningProcs)
	}
	ex.Close()
	if b, err := os.ReadFile(pidFile2); err == nil {
		if p, _ := strconv.Atoi(strings.TrimSpace(string(b))); p > 0 {
			waitForPIDGone(t, p)
		}
	}
}

func TestSendCommandInputDoesNotDeadlockOnFullPipe(t *testing.T) {
	ws := t.TempDir()
	ex := NewExecutor(&config.Config{ConnectedFolders: []string{ws}}, nil, nil, nil)
	defer ex.Close()

	// Start a child process that sleeps without reading stdin
	res, err := ex.toolRunCommand(context.Background(), map[string]any{
		"command":    "sleep 30",
		"timeout_ms": 40,
	})
	if err != nil {
		t.Fatalf("failed to start command: %v", err)
	}
	cmdID := res["command_id"].(string)

	// Write more than the Linux default 64 KB pipe buffer asynchronously so Write blocks
	writeDone := make(chan struct{})
	go func() {
		defer close(writeDone)
		_, _ = ex.toolSendCommandInput(context.Background(), map[string]any{
			"command_id": cmdID,
			"input":      strings.Repeat("X", 512*1024),
			"wait_ms":    0,
		})
	}()
	time.Sleep(50 * time.Millisecond)

	// proc.mu must be unlocked so terminate kills the child immediately without deadlocking and unblocks Write.
	termDone := make(chan error, 1)
	go func() {
		_, terr := ex.toolSendCommandInput(context.Background(), map[string]any{
			"command_id": cmdID,
			"terminate":  true,
			"wait_ms":    200,
		})
		termDone <- terr
	}()

	select {
	case err := <-termDone:
		if err != nil {
			t.Fatalf("terminate failed: %v", err)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("terminate deadlocked while pipe was full")
	}
	select {
	case <-writeDone:
	case <-time.After(2 * time.Second):
		t.Fatal("blocked stdin write was not unblocked after termination")
	}
}
