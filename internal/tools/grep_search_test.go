package tools

import (
	"bytes"
	"context"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/sam/gemini-remote-linux/internal/config"
)

func TestGrepSearchRGAndGoFallbackParity(t *testing.T) {
	ws := t.TempDir()

	// Regular source file
	mustWrite := func(rel string, data []byte) {
		t.Helper()
		full := filepath.Join(ws, rel)
		if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
			t.Fatalf("mkdir %s: %v", rel, err)
		}
		if err := os.WriteFile(full, data, 0o600); err != nil {
			t.Fatalf("write %s: %v", rel, err)
		}
	}

	mustWrite("src/app.go", []byte("package main\n// NeedleToken here\nconst flag = \"--dash-query\"\nvar x = \"foo123\"\nvar y = \"alpha[0\"\n"))
	mustWrite("src/upper.txt", []byte("ALPHA[0 matched\n"))

	// Build artifact directory should be skipped
	mustWrite("target/debug/out.txt", []byte("NeedleToken inside rust target\n"))
	mustWrite("build/out.txt", []byte("NeedleToken inside gradle build\n"))
	mustWrite("dist/bundle.js", []byte("NeedleToken inside dist\n"))
	mustWrite(".venv/lib.py", []byte("NeedleToken inside venv\n"))

	// Binary files (early NUL byte detection) should be skipped by both paths
	binWithNul := append([]byte("header\x00"), bytes.Repeat([]byte("NeedleToken\n"), 2000)...)
	mustWrite("src/binary_no_ext", binWithNul)
	// Extension-based pre-skipping is verified as a Go fallback optimization
	mustWrite("src/fake.rlib", []byte("ExtSkipOnlyToken inside rlib\n"))

	ex := NewExecutor(&config.Config{ConnectedFolders: []string{ws}}, nil, nil, nil)

	modes := []struct {
		name      string
		disableRG bool
	}{
		{name: "go-fallback", disableRG: true},
	}
	if _, err := exec.LookPath("rg"); err == nil {
		modes = append(modes, struct {
			name      string
			disableRG bool
		}{name: "ripgrep", disableRG: false})
	}

	for _, mode := range modes {
		t.Run(mode.name, func(t *testing.T) {
			limits := defaultGrepLimits()
			limits.disableRG = mode.disableRG

			// 1) Verify build directories and binary files are excluded
			res, err := ex.toolGrepSearchWithLimits(context.Background(), map[string]any{
				"path":  ws,
				"query": "NeedleToken",
			}, limits)
			if err != nil {
				t.Fatalf("grep failed: %v", err)
			}
			matches, _ := res["matches"].([]map[string]any)
			if len(matches) != 1 {
				t.Fatalf("expected exactly 1 match (build/binary skipped), got %d: %+v", len(matches), matches)
			}
			if !strings.HasSuffix(matches[0]["path"].(string), filepath.Join("src", "app.go")) {
				t.Fatalf("unexpected match path: %+v", matches[0])
			}
			if matches[0]["line_number"] != 2 {
				t.Fatalf("unexpected line_number: %+v", matches[0])
			}

			// 2) Safely handle queries starting with a dash (-)
			dashRes, err := ex.toolGrepSearchWithLimits(context.Background(), map[string]any{
				"path":  ws,
				"query": "--dash-query",
			}, limits)
			if err != nil {
				t.Fatalf("dash query failed: %v", err)
			}
			if m, _ := dashRes["matches"].([]map[string]any); len(m) != 1 {
				t.Fatalf("expected 1 match for --dash-query, got %+v", m)
			}

			// 3) Regular expression search
			reRes, err := ex.toolGrepSearchWithLimits(context.Background(), map[string]any{
				"path":     ws,
				"query":    "foo[0-9]+",
				"is_regex": true,
			}, limits)
			if err != nil {
				t.Fatalf("regex query failed: %v", err)
			}
			if m, _ := reRes["matches"].([]map[string]any); len(m) != 1 {
				t.Fatalf("expected 1 regex match, got %+v", m)
			}

			// 4) Invalid regex fallback while preserving case_insensitive
			fbRes, err := ex.toolGrepSearchWithLimits(context.Background(), map[string]any{
				"path":             ws,
				"query":            "ALPHA[0",
				"is_regex":         true,
				"case_insensitive": true,
			}, limits)
			if err != nil {
				t.Fatalf("invalid regex fallback failed: %v", err)
			}
			if m, _ := fbRes["matches"].([]map[string]any); len(m) != 2 {
				t.Fatalf("expected 2 matches on invalid regex fallback, got %d: %+v", len(m), m)
			}

			// 5) Go fallback pre-skips binary extensions (.rlib) before opening
			if mode.disableRG {
				extRes, err := ex.toolGrepSearchWithLimits(context.Background(), map[string]any{
					"path":  ws,
					"query": "ExtSkipOnlyToken",
				}, limits)
				if err != nil {
					t.Fatalf("ext skip query failed: %v", err)
				}
				if m, _ := extRes["matches"].([]map[string]any); len(m) != 0 {
					t.Fatalf("expected 0 matches for skipped .rlib extension, got %+v", m)
				}
			}
		})
	}
}

func TestGrepSearchContextCancelAndLimits(t *testing.T) {
	ws := t.TempDir()
	for i := 0; i < 10; i++ {
		p := filepath.Join(ws, "file_"+string(rune('a'+i))+".txt")
		content := strings.Repeat("MATCH_LINE_CONTENT\n", 20)
		if err := os.WriteFile(p, []byte(content), 0o600); err != nil {
			t.Fatalf("write failed: %v", err)
		}
	}

	ex := NewExecutor(&config.Config{ConnectedFolders: []string{ws}}, nil, nil, nil)

	// 1) Already-canceled context returns an error
	canceledCtx, cancel := context.WithCancel(context.Background())
	cancel()
	limits := defaultGrepLimits()
	limits.disableRG = true
	if _, err := ex.toolGrepSearchWithLimits(canceledCtx, map[string]any{"path": ws, "query": "MATCH_LINE"}, limits); err == nil {
		t.Fatalf("canceled context should return an error")
	}

	// 2) Early stop and truncated=true at maxMatches limit
	limits = defaultGrepLimits()
	limits.disableRG = true
	limits.maxMatches = 5
	res, err := ex.toolGrepSearchWithLimits(context.Background(), map[string]any{"path": ws, "query": "MATCH_LINE"}, limits)
	if err != nil {
		t.Fatalf("maxMatches test failed: %v", err)
	}
	if m, _ := res["matches"].([]map[string]any); len(m) != 5 {
		t.Fatalf("expected 5 matches, got %d", len(m))
	}
	if trunc, _ := res["truncated"].(bool); !trunc {
		t.Fatalf("expected truncated=true when maxMatches hit")
	}

	// 3) Early stop and truncated=true at maxFiles limit
	limits = defaultGrepLimits()
	limits.disableRG = true
	limits.maxFiles = 2
	res, err = ex.toolGrepSearchWithLimits(context.Background(), map[string]any{"path": ws, "query": "NO_SUCH_TOKEN"}, limits)
	if err != nil {
		t.Fatalf("maxFiles test failed: %v", err)
	}
	if trunc, _ := res["truncated"].(bool); !trunc {
		t.Fatalf("expected truncated=true when maxFiles hit")
	}

	// 4) Early stop and truncated=true at maxBytes limit
	limits = defaultGrepLimits()
	limits.disableRG = true
	limits.maxBytes = 100
	res, err = ex.toolGrepSearchWithLimits(context.Background(), map[string]any{"path": ws, "query": "NO_SUCH_TOKEN"}, limits)
	if err != nil {
		t.Fatalf("maxBytes test failed: %v", err)
	}
	if trunc, _ := res["truncated"].(bool); !trunc {
		t.Fatalf("expected truncated=true when maxBytes hit")
	}

	// 5) On internal timeout, return partial results with truncated/timed_out instead of an error
	limits = defaultGrepLimits()
	limits.disableRG = true
	limits.timeout = time.Nanosecond
	time.Sleep(time.Millisecond)
	res, err = ex.toolGrepSearchWithLimits(context.Background(), map[string]any{"path": ws, "query": "MATCH_LINE"}, limits)
	if err != nil {
		t.Fatalf("internal timeout should return partial results: %v", err)
	}
	if trunc, _ := res["truncated"].(bool); !trunc {
		t.Fatalf("internal timeout should set truncated=true: %+v", res)
	}
}
