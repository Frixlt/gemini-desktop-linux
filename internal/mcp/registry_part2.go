package mcp

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
	"time"
)

func (r *Registry) execGitTool(ctx context.Context, toolName string, args map[string]any) (map[string]any, error) {
	repo, err := r.resolveGitRepoPath(toolName, args)
	if err != nil {
		return nil, err
	}
	cctx, cancel := context.WithTimeout(ctx, 20*time.Second)
	defer cancel()

	runGit := func(gitArgs ...string) (map[string]any, error) {
		cmd := exec.CommandContext(cctx, "git", append([]string{"-C", repo}, gitArgs...)...)
		outBuf := &cappedOutputBuffer{maxBytes: maxGitOutputBytes}
		cmd.Stdout = outBuf
		cmd.Stderr = outBuf
		err := cmd.Run()
		res := map[string]any{
			"repository": repo,
			"output":     outBuf.String(),
		}
		if err != nil {
			res["error"] = err.Error()
		}
		return res, nil
	}

	switch toolName {
	case "git_status":
		return runGit("status", "-sb")
	case "git_diff":
		staged, _ := args["staged"].(bool)
		if staged {
			return runGit("diff", "--staged")
		}
		if target, ok := args["target"].(string); ok && strings.TrimSpace(target) != "" {
			cleanTarget, err := validateGitRefArg("target", target)
			if err != nil {
				return nil, err
			}
			return runGit("diff", cleanTarget)
		}
		return runGit("diff")
	case "git_log":
		limit := 15
		for _, k := range []string{"limit", "max_count"} {
			switch n := args[k].(type) {
			case float64:
				if n > 0 {
					limit = int(n)
				}
			case int:
				if n > 0 {
					limit = n
				}
			case int64:
				if n > 0 {
					limit = int(n)
				}
			}
		}
		if limit > maxGitLogCount {
			limit = maxGitLogCount
		}
		gitArgs := []string{"log", "-n", fmt.Sprintf("%d", limit), "--oneline", "--decorate"}
		if rawPath, ok := args["path"].(string); ok && strings.TrimSpace(rawPath) != "" {
			cleanPath, err := validateGitPathFilter(rawPath)
			if err != nil {
				return nil, err
			}
			gitArgs = append(gitArgs, "--", cleanPath)
		}
		return runGit(gitArgs...)
	case "git_show":
		rev := "HEAD"
		for _, k := range []string{"commit", "revision"} {
			if v, ok := args[k].(string); ok && strings.TrimSpace(v) != "" {
				cleanRev, err := validateGitRefArg(k, v)
				if err != nil {
					return nil, err
				}
				rev = cleanRev
				break
			}
		}
		gitArgs := []string{"show", rev}
		if rawPath, ok := args["path"].(string); ok && strings.TrimSpace(rawPath) != "" {
			// Official git_mcp_server 1.153 rule: disallow combining <rev>:<path> object lookup with path filter.
			if strings.Contains(rev, ":") {
				return nil, fmt.Errorf("cannot combine path %q with object %q; pass a commit ref with path, or omit path when using <rev>:<path>", rawPath, rev)
			}
			cleanPath, err := validateGitPathFilter(rawPath)
			if err != nil {
				return nil, err
			}
			gitArgs = append(gitArgs, "--", cleanPath)
		}
		return runGit(gitArgs...)
	case "git_branch":
		return runGit("branch", "-a")
	case "git_checkout":
		branch, _ := args["branch"].(string)
		cleanBranch, err := validateGitRefArg("branch", branch)
		if err != nil {
			return nil, err
		}
		return runGit("checkout", cleanBranch)
	case "git_commit":
		msg, _ := args["message"].(string)
		if msg == "" {
			return nil, fmt.Errorf("message parameter is required")
		}
		return runGit("commit", "-m", msg)
	case "git_push":
		gitArgs := []string{"push"}
		if setUpstream, _ := args["set_upstream"].(bool); setUpstream {
			gitArgs = append(gitArgs, "-u")
		}
		remote, _ := args["remote"].(string)
		branch, _ := args["branch"].(string)
		remote = strings.TrimSpace(remote)
		branch = strings.TrimSpace(branch)
		if remote != "" {
			cleanRemote, err := validateGitRefArg("remote", remote)
			if err != nil {
				return nil, err
			}
			gitArgs = append(gitArgs, cleanRemote)
		} else if branch != "" {
			gitArgs = append(gitArgs, "origin")
		}
		if branch != "" {
			cleanBranch, err := validateGitRefArg("branch", branch)
			if err != nil {
				return nil, err
			}
			gitArgs = append(gitArgs, cleanBranch)
		}
		return runGit(gitArgs...)
	default:
		return nil, fmt.Errorf("unsupported git MCP tool: %s", toolName)
	}
}

func (r *Registry) allowedVaultRoots() []string {
	var roots []string
	if v := strings.TrimSpace(r.cfg.GetObsidianVaultDir()); v != "" {
		roots = append(roots, v)
	}
	roots = append(roots, r.cfg.CloneConnectedFolders()...)
	if home, err := os.UserHomeDir(); err == nil && home != "" {
		roots = append(roots, filepath.Join(home, "Documents"))
	}
	return roots
}

func isWithinRoot(root, candidate string) bool {
	rootAbs, err := filepath.Abs(root)
	if err != nil {
		return false
	}
	if resolved, err := filepath.EvalSymlinks(rootAbs); err == nil {
		rootAbs = resolved
	}
	candAbs, err := filepath.Abs(candidate)
	if err != nil {
		return false
	}
	if resolved, err := filepath.EvalSymlinks(candAbs); err == nil {
		candAbs = resolved
	} else {
		// For files that do not exist yet (write targets), resolve symlinks on the nearest existing ancestor,
		// and immediately reject any dangling symlink along the path to prevent escapes.
		cur := candAbs
		var tail []string
		resolvedTail := false
		for {
			if fi, lerr := os.Lstat(cur); lerr == nil && fi.Mode()&os.ModeSymlink != 0 {
				return false
			}
			parent := filepath.Dir(cur)
			if parent == cur {
				return false
			}
			tail = append([]string{filepath.Base(cur)}, tail...)
			cur = parent
			if resolvedParent, rerr := filepath.EvalSymlinks(cur); rerr == nil {
				check := resolvedParent
				for _, seg := range tail {
					check = filepath.Join(check, seg)
					if fi, lerr := os.Lstat(check); lerr == nil && fi.Mode()&os.ModeSymlink != 0 {
						return false
					}
				}
				candAbs = check
				resolvedTail = true
				break
			}
		}
		if !resolvedTail {
			return false
		}
	}
	rel, err := filepath.Rel(rootAbs, candAbs)
	if err != nil {
		return false
	}
	return rel == "." || (rel != ".." && !strings.HasPrefix(rel, ".."+string(os.PathSeparator)))
}

func (r *Registry) vaultRoot(args map[string]any) (string, error) {
	if v, ok := args["vault_path"].(string); ok && strings.TrimSpace(v) != "" {
		for _, allowed := range r.allowedVaultRoots() {
			if isWithinRoot(allowed, v) {
				abs, err := filepath.Abs(v)
				if err != nil {
					return "", err
				}
				return abs, nil
			}
		}
		return "", fmt.Errorf("disallowed vault_path: %s", v)
	}
	if v := strings.TrimSpace(r.cfg.GetObsidianVaultDir()); v != "" {
		return v, nil
	}
	if first := r.cfg.FirstConnectedFolder(); first != "" {
		return first, nil
	}
	home, _ := os.UserHomeDir()
	return filepath.Join(home, "Documents"), nil
}

func safeVaultPath(vault, note string) (string, error) {
	note = strings.TrimSpace(note)
	if note == "" || strings.IndexByte(note, 0) != -1 {
		return "", fmt.Errorf("invalid note_path")
	}
	if filepath.IsAbs(note) {
		return "", fmt.Errorf("only vault-relative paths are allowed: %s", note)
	}
	full := filepath.Join(vault, note)
	if !isWithinRoot(vault, full) {
		return "", fmt.Errorf("cannot access path outside the vault: %s", note)
	}
	return full, nil
}

func (r *Registry) execObsidianTool(_ context.Context, toolName string, args map[string]any) (map[string]any, error) {
	vault, err := r.vaultRoot(args)
	if err != nil {
		return nil, err
	}
	switch toolName {
	case "obsidian_list_notes":
		var notes []string
		_ = filepath.WalkDir(vault, func(path string, d os.DirEntry, err error) error {
			if err != nil {
				return nil
			}
			if d.IsDir() && (strings.HasPrefix(d.Name(), ".") || d.Name() == "node_modules") {
				return filepath.SkipDir
			}
			if !d.IsDir() && strings.HasSuffix(strings.ToLower(d.Name()), ".md") {
				rel, err := filepath.Rel(vault, path)
				if err == nil {
					notes = append(notes, rel)
				}
			}
			if len(notes) >= 200 {
				return io.EOF
			}
			return nil
		})
		return map[string]any{"vault": vault, "notes": notes}, nil

	case "obsidian_read_note":
		note, _ := args["note_path"].(string)
		full, err := safeVaultPath(vault, note)
		if err != nil {
			return map[string]any{"error": err.Error()}, nil
		}
		data, err := os.ReadFile(full)
		if err != nil {
			return map[string]any{"error": err.Error()}, nil
		}
		return map[string]any{"note_path": note, "content": string(data)}, nil

	case "obsidian_write_note":
		note, _ := args["note_path"].(string)
		content, _ := args["content"].(string)
		full, err := safeVaultPath(vault, note)
		if err != nil {
			return map[string]any{"error": err.Error()}, nil
		}
		if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
			return map[string]any{"error": err.Error()}, nil
		}
		if err := os.WriteFile(full, []byte(content), 0o644); err != nil {
			return map[string]any{"error": err.Error()}, nil
		}
		return map[string]any{"success": true, "note_path": note}, nil

	case "obsidian_search_notes":
		query, _ := args["query"].(string)
		qLower := strings.ToLower(query)
		var matches []map[string]any
		_ = filepath.WalkDir(vault, func(path string, d os.DirEntry, err error) error {
			if err != nil {
				return nil
			}
			if d.Type()&os.ModeSymlink != 0 {
				return nil
			}
			if d.IsDir() && (strings.HasPrefix(d.Name(), ".") || d.Name() == "node_modules") {
				return filepath.SkipDir
			}
			if !d.IsDir() && strings.HasSuffix(strings.ToLower(d.Name()), ".md") {
				info, ierr := d.Info()
				if ierr != nil || !info.Mode().IsRegular() || info.Size() > maxObsidianSearchFileBytes {
					return nil
				}
				f, oerr := os.Open(path)
				if oerr != nil {
					return nil
				}
				data, rerr := io.ReadAll(io.LimitReader(f, maxObsidianSearchFileBytes+1))
				_ = f.Close()
				if rerr == nil && len(data) <= maxObsidianSearchFileBytes && strings.Contains(strings.ToLower(string(data)), qLower) {
					rel, _ := filepath.Rel(vault, path)
					matches = append(matches, map[string]any{"note_path": rel})
				}
			}
			if len(matches) >= 50 {
				return io.EOF
			}
			return nil
		})
		return map[string]any{"query": query, "matches": matches}, nil

	default:
		return nil, fmt.Errorf("unsupported obsidian MCP tool: %s", toolName)
	}
}

const (
	mcpStdioIdleTimeout         = 2 * time.Minute
	mcpStdioSubagentIdleTimeout = 20 * time.Minute
	maxMCPStdioLineBytes        = 8 << 20 // 8MB
	mcpStdioCancelWaitTime      = 500 * time.Millisecond
	mcpStdioSubagentTermGrace   = 750 * time.Millisecond
)

type mcpStdioReply struct {
	result map[string]any
	rpcErr map[string]any
	err    error
}

// mcpStdioSession keeps an external stdio MCP server process alive for reuse
// and multiplexes concurrent JSON-RPC calls by ID via a single background reader goroutine.
type mcpStdioSession struct {
	mu        sync.Mutex
	writeMu   sync.Mutex
	serverID  string
	cmd       *exec.Cmd
	stdin     io.WriteCloser
	reader    *bufio.Reader
	closed    bool
	inFlight  int
	pending   map[int64]chan mcpStdioReply
	idleTimer *time.Timer
	onIdle    func(*mcpStdioSession)
}

func (s *mcpStdioSession) startReader() {
	go func() {
		var readErr error
		for {
			line, err := readLineLimited(s.reader, maxMCPStdioLineBytes)
			if err != nil {
				readErr = err
				break
			}
			line = bytes.TrimSpace(line)
			if len(line) == 0 {
				continue
			}
			var msg struct {
				ID     int64          `json:"id"`
				Result map[string]any `json:"result"`
				Error  map[string]any `json:"error"`
			}
			if json.Unmarshal(line, &msg) != nil || msg.ID == 0 {
				continue
			}
			s.mu.Lock()
			ch, ok := s.pending[msg.ID]
			if ok {
				delete(s.pending, msg.ID)
			}
			s.mu.Unlock()
			if ok {
				ch <- mcpStdioReply{result: msg.Result, rpcErr: msg.Error}
			}
		}

		if readErr == nil {
			readErr = io.EOF
		}
		s.mu.Lock()
		pending := s.pending
		s.pending = nil
		s.closeLocked()
		s.mu.Unlock()

		for _, ch := range pending {
			select {
			case ch <- mcpStdioReply{err: readErr}:
			default:
			}
		}
	}()
}

func (s *mcpStdioSession) close() {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.closeLocked()
}
