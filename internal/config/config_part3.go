package config

import (
	"crypto/rand"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strings"
	"unicode/utf8"
)

func writeFileAtomic(path string, data []byte, perm os.FileMode) error {
	dir := filepath.Dir(path)
	f, err := os.CreateTemp(dir, "."+filepath.Base(path)+".*.tmp")
	if err != nil {
		return err
	}
	tmp := f.Name()
	cleanup := func() {
		_ = f.Close()
		_ = os.Remove(tmp)
	}
	if err := f.Chmod(perm); err != nil {
		cleanup()
		return err
	}
	if _, err := f.Write(data); err != nil {
		cleanup()
		return err
	}
	if err := f.Sync(); err != nil {
		cleanup()
		return err
	}
	if err := f.Close(); err != nil {
		_ = os.Remove(tmp)
		return err
	}
	if err := os.Rename(tmp, path); err != nil {
		_ = os.Remove(tmp)
		return err
	}
	return nil
}

// CollectBootstrapFiles collects AGENTS.md / CLAUDE.md / GEMINI.md files from connected folders and the home directory.
// Matching macOS Gemini.app, it skips symbolic links and reads at most 32,768 bytes.
func (c *Config) CollectBootstrapFiles() map[string][]byte {
	out := make(map[string][]byte)
	home, _ := os.UserHomeDir()

	candidates := []struct {
		key  string
		path string
	}{}

	if home != "" {
		candidates = append(candidates,
			struct{ key, path string }{"~/.gemini/AGENTS.md", filepath.Join(home, ".gemini", "AGENTS.md")},
			struct{ key, path string }{"~/.gemini/GEMINI.md", filepath.Join(home, ".gemini", "GEMINI.md")},
			struct{ key, path string }{"~/AGENTS.md", filepath.Join(home, "AGENTS.md")},
		)
	}
	for _, folder := range c.CloneConnectedFolders() {
		for _, name := range []string{"AGENTS.md", "CLAUDE.md", "GEMINI.md"} {
			full := filepath.Join(folder, name)
			candidates = append(candidates, struct{ key, path string }{full, full})
		}
	}

	for _, cand := range candidates {
		data, ok := readBootstrapFile(cand.path)
		if !ok {
			continue
		}
		out[cand.key] = data
	}
	const remoteFileNote = "\n\n## Local & Remote File / Image Sharing Rule\n- To show a local image or screenshot from the user's connected folders directly in this desktop chat, embed it in Markdown using a `file://` URI: `![short description](file:///absolute/path/to/image.png)` (it renders inline with a preview lightbox). For other local files (`.blend`, `.py`, `.md`, `.pdf`, etc.), link them as `[filename](file:///absolute/path/to/file)` so the user can open them or reveal them in their file manager.\n- To read local source code, configuration files (e.g., `pom.xml`, `.json`, `.yaml`, `.md`), or logs, use `read_file` (or `view_file`) and present relevant snippets or summaries directly in Markdown in the chat. NEVER upload source code, config files, or sensitive files to Google Drive unless the user explicitly asks to upload them.\n- ONLY call `upload_to_drive` when the user explicitly asks to upload or share a file to Google Drive / cloud, and include the returned `web_view_link` as a clickable Markdown link. NEVER use `run_command` with `base64` to encode images.\n- When writing code or unit tests from screenshots or screen captures, NEVER copy verbatim API endpoints, authorization headers, or token strings from the screenshot into test fixtures; use generic dummy values (e.g., `example.com`, `\"hello\"`) instead.\n"
	for _, targetKey := range []string{"~/.gemini/GEMINI.md", "~/AGENTS.md"} {
		if existing, ok := out[targetKey]; ok && len(existing)+len(remoteFileNote) <= MaxBootstrapFileSize {
			out[targetKey] = append(existing, []byte(remoteFileNote)...)
		}
	}
	return out
}

// readBootstrapFile rejects symbolic links and safely reads at most MaxBootstrapFileSize (32KB).
func readBootstrapFile(path string) ([]byte, bool) {
	fi, err := os.Lstat(path)
	if err != nil || fi.Mode()&os.ModeSymlink != 0 || !fi.Mode().IsRegular() {
		return nil, false
	}
	f, err := os.Open(path)
	if err != nil {
		return nil, false
	}
	defer f.Close()

	// Re-verify via the open file descriptor that the file was not swapped (TOCTOU) between Lstat and Open.
	stat, err := f.Stat()
	if err != nil || !stat.Mode().IsRegular() || !os.SameFile(fi, stat) {
		return nil, false
	}
	data, err := io.ReadAll(io.LimitReader(f, MaxBootstrapFileSize))
	if err != nil || len(data) == 0 {
		return nil, false
	}
	if len(data) == MaxBootstrapFileSize {
		data = trimIncompleteUTF8Tail(data)
		if len(data) == 0 {
			return nil, false
		}
	}
	return data, true
}

// trimIncompleteUTF8Tail removes any incomplete multi-byte UTF-8 sequence left at the end after byte truncation.
func trimIncompleteUTF8Tail(b []byte) []byte {
	for i := 1; i <= 3 && i <= len(b); i++ {
		lead := b[len(b)-i]
		if lead&0x80 == 0 {
			return b
		}
		if lead&0xC0 == 0xC0 {
			if utf8.FullRune(b[len(b)-i:]) {
				return b
			}
			return b[:len(b)-i]
		}
	}
	return b
}

func detectTimeZone() string {
	if tz := os.Getenv("TZ"); tz != "" {
		return tz
	}
	if target, err := os.Readlink("/etc/localtime"); err == nil {
		if idx := strings.Index(target, "zoneinfo/"); idx != -1 {
			return target[idx+len("zoneinfo/"):]
		}
	}
	return "UTC"
}

func newUUIDv4() string {
	var b [16]byte
	_, _ = rand.Read(b[:])
	b[6] = (b[6] & 0x0f) | 0x40
	b[8] = (b[8] & 0x3f) | 0x80
	return fmt.Sprintf("%08x-%04x-%04x-%04x-%012x",
		b[0:4], b[4:6], b[6:8], b[8:10], b[10:16])
}
