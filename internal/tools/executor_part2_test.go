package tools

import (
	"context"
	"github.com/sam/gemini-remote-linux/internal/config"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"testing"
	"time"
)

func TestRunPythonCappedOutputAndProcessGroupKill(t *testing.T) {
	if _, err := exec.LookPath("python3"); err != nil {
		t.Skip("python3 is not installed")
	}
	ws := t.TempDir()
	ex := NewExecutor(&config.Config{ConnectedFolders: []string{ws}}, nil, nil, nil)
	defer ex.Close()

	// 1) Verify large output cap (cappedBuffer)
	res, err := ex.toolRunPython(context.Background(), map[string]any{
		"code": `print("hello world " * 40000)`,
	})
	if err != nil {
		t.Fatalf("toolRunPython failed: %v", err)
	}
	out, _ := res["stdout"].(string)
	if len(out) > 20000 {
		t.Fatalf("stdout should be truncated within limit: len=%d", len(out))
	}

	// 2) Verify grandchild cleanup on cancel
	pidFile := filepath.Join(ws, "py_child.pid")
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
	_, _ = ex.toolRunPython(cctx, map[string]any{
		"code": `import subprocess, time
p = subprocess.Popen(["sleep", "60"])
open(` + strconv.Quote(pidFile) + `, "w").write(str(p.pid))
time.sleep(60)`,
	})
	if b, err := os.ReadFile(pidFile); err == nil {
		if gpid, _ := strconv.Atoi(strings.TrimSpace(string(b))); gpid > 0 {
			waitForPIDGone(t, gpid)
		}
	}
}

func TestListDirectoryFindByNameGrepSearchSchemaAlignment(t *testing.T) {
	ws := t.TempDir()
	subDir := filepath.Join(ws, "alpha")
	deepDir := filepath.Join(subDir, "beta")
	if err := os.MkdirAll(deepDir, 0o755); err != nil {
		t.Fatalf("failed to create directory: %v", err)
	}
	rootFile := filepath.Join(ws, "root.txt")
	subFile := filepath.Join(subDir, "item.txt")
	deepFile := filepath.Join(deepDir, "deep.txt")
	for p, body := range map[string]string{
		rootFile: "Alpha[0] foo123 aXb\n",
		subFile:  "alpha[0] bar\n",
		deepFile: "deep match\n",
	} {
		if err := os.WriteFile(p, []byte(body), 0o600); err != nil {
			t.Fatalf("failed to create file: %v", err)
		}
	}
	ex := NewExecutor(&config.Config{ConnectedFolders: []string{ws}}, nil, nil, nil)

	// 1) list_directory recursive + max_depth
	resD1, err := ex.toolListDirectory(map[string]any{"path": ws, "recursive": true, "max_depth": 1})
	if err != nil {
		t.Fatalf("list_directory(max_depth=1) failed: %v", err)
	}
	entriesD1 := resD1["entries"].([]map[string]any)
	if len(entriesD1) != 2 { // alpha, root.txt
		t.Fatalf("max_depth=1 result count mismatch: got=%d (%v)", len(entriesD1), entriesD1)
	}
	resD2, err := ex.toolListDirectory(map[string]any{"path": ws, "recursive": true, "max_depth": 2})
	if err != nil {
		t.Fatalf("list_directory(max_depth=2) failed: %v", err)
	}
	entriesD2 := resD2["entries"].([]map[string]any)
	if len(entriesD2) != 4 { // alpha, alpha/beta, alpha/item.txt, root.txt (excluding deep.txt)
		t.Fatalf("max_depth=2 result count mismatch: got=%d (%v)", len(entriesD2), entriesD2)
	}

	// 2) find_by_name type filter (file / directory / any) + max_depth
	resFiles, err := ex.toolFindByName(map[string]any{"directory": ws, "pattern": "*", "type": "file"})
	if err != nil {
		t.Fatalf("find_by_name(type=file) failed: %v", err)
	}
	fileMatches := resFiles["matches"].([]string)
	if len(fileMatches) != 3 {
		t.Fatalf("type=file result mismatch: got=%v", fileMatches)
	}
	resDirs, err := ex.toolFindByName(map[string]any{"directory": ws, "pattern": "*", "type": "directory"})
	if err != nil {
		t.Fatalf("find_by_name(type=directory) failed: %v", err)
	}
	dirMatches := resDirs["matches"].([]string)
	if len(dirMatches) != 2 {
		t.Fatalf("type=directory result mismatch: got=%v", dirMatches)
	}
	resDepth1Files, err := ex.toolFindByName(map[string]any{"directory": ws, "pattern": "*", "type": "file", "max_depth": 1})
	if err != nil {
		t.Fatalf("find_by_name(max_depth=1) failed: %v", err)
	}
	if got := resDepth1Files["matches"].([]string); len(got) != 1 || got[0] != rootFile {
		t.Fatalf("max_depth=1 file limit failed: got=%v", got)
	}

	// 3) grep_search: is_regex=false (literal), is_regex=true (regex), invalid regex fallback keeping case_insensitive
	litRes, err := ex.toolGrepSearch(context.Background(), map[string]any{"path": ws, "query": "a.b", "is_regex": false})
	if err != nil {
		t.Fatalf("grep_search(is_regex=false) failed: %v", err)
	}
	if matches, _ := litRes["matches"].([]map[string]any); len(matches) != 0 {
		t.Fatalf("'a.b' must not match 'aXb' when is_regex=false: %v", matches)
	}
	reRes, err := ex.toolGrepSearch(context.Background(), map[string]any{"path": ws, "query": "foo[0-9]+", "is_regex": true})
	if err != nil {
		t.Fatalf("grep_search(is_regex=true) failed: %v", err)
	}
	if matches, _ := reRes["matches"].([]map[string]any); len(matches) != 1 {
		t.Fatalf("is_regex=true regex match failed: %v", matches)
	}
	fallbackRes, err := ex.toolGrepSearch(context.Background(), map[string]any{"path": ws, "query": "ALPHA[0", "is_regex": true, "case_insensitive": true})
	if err != nil {
		t.Fatalf("grep_search(regex fallback) failed: %v", err)
	}
	if matches, _ := fallbackRes["matches"].([]map[string]any); len(matches) != 2 {
		t.Fatalf("case_insensitive should be preserved on invalid regex fallback (expected 2): got=%d (%v)", len(matches), matches)
	}
}

func TestDriveWorkspaceCompatibilityAndTempFallback(t *testing.T) {
	ws := t.TempDir()
	ex := NewExecutor(&config.Config{ConnectedFolders: []string{ws}}, nil, nil, nil)

	// 1) Verify ConvertToWorkspaceFormat mapping
	cases := map[string]string{
		"/tmp/report.docx": "application/vnd.google-apps.document",
		"/tmp/sheet.xlsx":  "application/vnd.google-apps.spreadsheet",
		"/tmp/deck.pptx":   "application/vnd.google-apps.presentation",
		"/tmp/data.tsv":    "application/vnd.google-apps.spreadsheet",
		"/tmp/photo.png":   "",
	}
	for path, want := range cases {
		if got := workspaceTargetMimeType(path, ""); got != want {
			t.Fatalf("workspaceTargetMimeType(%q): got=%q want=%q", path, got, want)
		}
	}

	// 2) Generate temp directory fallback path when DestinationPath is omitted
	p, err := ex.resolveDriveDestPath(context.Background(), "", "1AbC_xyz-99", ".pdf")
	if err != nil {
		t.Fatalf("temp path fallback failed: %v", err)
	}
	if !strings.HasSuffix(p, "1AbC_xyz-99.pdf") || !strings.Contains(p, "gemini-drive-downloads") {
		t.Fatalf("temp path format mismatch: %s", p)
	}

	// 3) Preserve workspace boundary check for explicit paths
	if _, err := ex.resolveDriveDestPath(context.Background(), "/etc/passwd", "1AbC", ""); err == nil {
		t.Fatal("explicit path outside workspace should be rejected")
	}
	inWS := filepath.Join(ws, "out.pdf")
	if got, err := ex.resolveDriveDestPath(context.Background(), inWS, "1AbC", ".pdf"); err != nil || got != inWS {
		t.Fatalf("failed to allow path inside workspace: got=%q err=%v", got, err)
	}
}

func TestParseSkillFrontmatterAndGranularCUADispatch(t *testing.T) {
	name, desc := parseSkillFrontmatter("---\nname: my-skill\ndescription: \"test skill description\"\n---\n# Body\n")
	if name != "my-skill" || desc != "test skill description" {
		t.Fatalf("frontmatter parse mismatch: name=%q desc=%q", name, desc)
	}

	// Among granular CUA tools, run_applescript should not fall through to MCP and must return a clear Linux unsupported error.
	ws := t.TempDir()
	ex := NewExecutor(&config.Config{ConnectedFolders: []string{ws}}, nil, nil, nil)
	resp := ex.ExecuteCall(context.Background(), CallRequest{
		ID:   "call_1",
		Name: "client:run_applescript",
		Args: map[string]any{"Script": `tell application "Notes" to count notes`},
	}, true)
	errStr, _ := resp.Response["error"].(string)
	if !strings.Contains(errStr, "macOS-only") {
		t.Fatalf("run_applescript error message mismatch: %+v", resp.Response)
	}
}

func TestWaitForProcessExitNoReap(t *testing.T) {
	cmd := exec.Command("sh", "-c", "exit 0")
	if err := cmd.Start(); err != nil {
		t.Fatalf("cmd.Start failed: %v", err)
	}
	if err := waitForProcessExitNoReap(cmd); err != nil {
		t.Fatalf("waitForProcessExitNoReap failed: %v", err)
	}
	if cmd.ProcessState != nil {
		t.Fatalf("expected child not to be reaped yet before cmd.Wait()")
	}
	if err := cmd.Wait(); err != nil {
		t.Fatalf("cmd.Wait after waitid(WNOWAIT) failed: %v", err)
	}
}

func TestReplaceAndMultiReplaceReturnUnifiedDiff(t *testing.T) {
	ws := t.TempDir()
	p := filepath.Join(ws, "sample.go")
	orig := "package main\n\nfunc main() {\n\toldOne := 1\n\tprintln(oldOne)\n\toldTwo := 2\n\tprintln(oldTwo)\n}\n"
	if err := os.WriteFile(p, []byte(orig), 0o644); err != nil {
		t.Fatalf("write failed: %v", err)
	}
	ex := NewExecutor(&config.Config{ConnectedFolders: []string{ws}}, nil, nil, nil)

	// Single replace
	res, err := ex.toolReplaceFileContent(map[string]any{
		"TargetFile":         p,
		"TargetContent":      "\toldOne := 1\n\tprintln(oldOne)",
		"ReplacementContent": "\tnewOne := 10\n\tprintln(newOne)",
	})
	if err != nil {
		t.Fatalf("toolReplaceFileContent failed: %v", err)
	}
	if res["success"] != true || res["path"] != p {
		t.Fatalf("existing keys not preserved: %+v", res)
	}
	diff, _ := res["diff"].(string)
	for _, want := range []string{"@@ L4-L5 @@", "- \toldOne := 1", "- \tprintln(oldOne)", "+ \tnewOne := 10", "+ \tprintln(newOne)"} {
		if !strings.Contains(diff, want) {
			t.Fatalf("single replace diff missing %q:\n%s", want, diff)
		}
	}

	// Multi replace
	mres, err := ex.toolMultiReplaceFileContent(map[string]any{
		"TargetFile": p,
		"ReplacementChunks": []any{
			map[string]any{"TargetContent": "newOne := 10", "ReplacementContent": "finalOne := 100"},
			map[string]any{"TargetContent": "oldTwo := 2", "ReplacementContent": "finalTwo := 200"},
		},
	})
	if err != nil {
		t.Fatalf("toolMultiReplaceFileContent failed: %v", err)
	}
	if mres["success"] != true || mres["path"] != p || mres["applied_edits"] != 2 {
		t.Fatalf("existing multi keys not preserved: %+v", mres)
	}
	mdiff, _ := mres["diff"].(string)
	for _, want := range []string{"@@ L4-L4 @@", "- newOne := 10", "+ finalOne := 100", "@@ L6-L6 @@", "- oldTwo := 2", "+ finalTwo := 200"} {
		if !strings.Contains(mdiff, want) {
			t.Fatalf("multi replace diff missing %q:\n%s", want, mdiff)
		}
	}
}
