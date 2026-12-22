package config

import (
	"bytes"
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"unicode/utf8"
)

func TestLoadOrInitCreatesDefaultWhenNotExist(t *testing.T) {
	xdg := t.TempDir()
	t.Setenv("XDG_CONFIG_HOME", xdg)

	cfg, err := LoadOrInit()
	if err != nil {
		t.Fatalf("initial LoadOrInit failed: %v", err)
	}
	if cfg.DeviceID == "" {
		t.Fatalf("expected default DeviceID to be generated")
	}
	cfgPath := filepath.Join(xdg, "gemini-remote", "config.json")
	if _, err := os.Stat(cfgPath); err != nil {
		t.Fatalf("expected config.json to be saved: %v", err)
	}
}

func TestLoadOrInitPreservesCorruptConfig(t *testing.T) {
	xdg := t.TempDir()
	t.Setenv("XDG_CONFIG_HOME", xdg)

	dir := filepath.Join(xdg, "gemini-remote")
	if err := os.MkdirAll(dir, 0o700); err != nil {
		t.Fatalf("failed to create config directory: %v", err)
	}
	cfgPath := filepath.Join(dir, "config.json")
	corrupt := []byte(`{"device_id": "KEEP-ME", broken json`)
	if err := os.WriteFile(cfgPath, corrupt, 0o600); err != nil {
		t.Fatalf("failed to write corrupt config file: %v", err)
	}

	if _, err := LoadOrInit(); err == nil {
		t.Fatalf("expected error for corrupt config.json")
	}

	after, err := os.ReadFile(cfgPath)
	if err != nil {
		t.Fatalf("failed to re-read corrupt config file: %v", err)
	}
	if !bytes.Equal(after, corrupt) {
		t.Fatalf("corrupt config.json was overwritten: got=%q want=%q", string(after), string(corrupt))
	}
}

func TestLoadOrInitIOErrorNotOverwritten(t *testing.T) {
	xdg := t.TempDir()
	t.Setenv("XDG_CONFIG_HOME", xdg)

	// When config.json path is a directory, ReadFile returns an I/O error rather than ErrNotExist.
	cfgPath := filepath.Join(xdg, "gemini-remote", "config.json")
	if err := os.MkdirAll(cfgPath, 0o700); err != nil {
		t.Fatalf("failed to create directory: %v", err)
	}

	if _, err := LoadOrInit(); err == nil {
		t.Fatalf("expected error on read I/O failure")
	}
	st, err := os.Stat(cfgPath)
	if err != nil || !st.IsDir() {
		t.Fatalf("existing path must remain untouched: st=%v, err=%v", st, err)
	}
}

func TestCollectBootstrapFilesLimitSymlinkAndUTF8Boundary(t *testing.T) {
	home := t.TempDir()
	t.Setenv("HOME", home)
	folder := t.TempDir()

	// 1) Symbolic links must be skipped.
	secret := filepath.Join(folder, "secret.txt")
	if err := os.WriteFile(secret, []byte("secret-content"), 0o600); err != nil {
		t.Fatalf("failed to create secret file: %v", err)
	}
	symPath := filepath.Join(folder, "CLAUDE.md")
	if err := os.Symlink(secret, symPath); err != nil {
		t.Fatalf("failed to create symbolic link: %v", err)
	}

	// 2) Construct input so a 3-byte UTF-8 character ('€') is split at the 32KB (32768) boundary:
	// 32768 = 3 * 10922 + 2 -> byte 32768 cuts right after the second byte of '€'.
	largePath := filepath.Join(folder, "AGENTS.md")
	largeContent := strings.Repeat("€", 12000) // 36000 bytes
	if err := os.WriteFile(largePath, []byte(largeContent), 0o600); err != nil {
		t.Fatalf("failed to create large AGENTS.md: %v", err)
	}

	cfg := &Config{ConnectedFolders: []string{folder}}
	files := cfg.CollectBootstrapFiles()

	if _, exists := files[symPath]; exists {
		t.Fatalf("symbolic link file (%s) must not be collected", symPath)
	}

	got, ok := files[largePath]
	if !ok {
		t.Fatalf("expected large AGENTS.md to be collected")
	}
	if len(got) > MaxBootstrapFileSize {
		t.Fatalf("collected size exceeded MaxBootstrapFileSize (%d): %d", MaxBootstrapFileSize, len(got))
	}
	if len(got) != 32766 {
		t.Fatalf("expected size truncated to 3-byte UTF-8 boundary (32766), got %d", len(got))
	}
	if !utf8.Valid(got) {
		t.Fatalf("truncated bootstrap file is not valid UTF-8")
	}
}

func TestCollectBootstrapFilesIncludesScreenshotHygieneRule(t *testing.T) {
	home := t.TempDir()
	t.Setenv("HOME", home)
	gemDir := filepath.Join(home, ".gemini")
	if err := os.MkdirAll(gemDir, 0o700); err != nil {
		t.Fatalf("failed to create .gemini directory: %v", err)
	}
	gemMD := filepath.Join(gemDir, "GEMINI.md")
	if err := os.WriteFile(gemMD, []byte("# User Notes\n"), 0o600); err != nil {
		t.Fatalf("failed to create GEMINI.md: %v", err)
	}

	cfg := &Config{}
	files := cfg.CollectBootstrapFiles()
	content := string(files["~/.gemini/GEMINI.md"])
	if !strings.Contains(content, "example.com") || !strings.Contains(content, "screenshots") {
		t.Fatalf("bootstrap file is missing screenshot fixture hygiene instructions: %q", content)
	}
	if len(content) > MaxBootstrapFileSize {
		t.Fatalf("bootstrap file size exceeded limit (%d): %d", MaxBootstrapFileSize, len(content))
	}
}

func TestConfigConcurrentSave(t *testing.T) {
	xdg := t.TempDir()
	t.Setenv("XDG_CONFIG_HOME", xdg)

	cfg, err := LoadOrInit()
	if err != nil {
		t.Fatalf("LoadOrInit failed: %v", err)
	}

	var wg sync.WaitGroup
	errCh := make(chan error, 16)
	for i := 0; i < 16; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if err := cfg.Save(); err != nil {
				errCh <- err
			}
		}()
	}
	wg.Wait()
	close(errCh)
	for err := range errCh {
		t.Fatalf("concurrent cfg.Save failed: %v", err)
	}

	cfgPath := filepath.Join(xdg, "gemini-remote", "config.json")
	data, err := os.ReadFile(cfgPath)
	if err != nil {
		t.Fatalf("failed to read saved config.json: %v", err)
	}
	var decoded Config
	if err := json.Unmarshal(data, &decoded); err != nil {
		t.Fatalf("saved config.json is invalid JSON: %v", err)
	}
	entries, err := os.ReadDir(filepath.Join(xdg, "gemini-remote"))
	if err != nil {
		t.Fatalf("failed to read config dir: %v", err)
	}
	for _, e := range entries {
		if strings.HasSuffix(e.Name(), ".tmp") {
			t.Fatalf("leftover temp file after concurrent Save: %s", e.Name())
		}
	}
}
