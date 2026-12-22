package tools

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/scotty"
	"io"
	"os"
	"path/filepath"
	"strings"
)

func isForbiddenSystemFolder(p string) bool {
	clean := filepath.Clean(p)
	if clean == "/" {
		return true
	}
	for _, sysRoot := range []string{"/etc", "/usr", "/var", "/bin", "/sbin", "/proc", "/sys", "/dev"} {
		if isPathWithin(sysRoot, clean) {
			return true
		}
	}
	return false
}

// validatePathInWorkspace verifies that rawPath is not sensitive and lies within ConnectedFolders.
func (e *Executor) validatePathInWorkspace(rawPath string) (string, error) {
	return e.validatePathInWorkspaceCtx(context.Background(), rawPath)
}

func (e *Executor) validatePathInWorkspaceCtx(ctx context.Context, rawPath string) (string, error) {
	trimmed := strings.TrimSpace(rawPath)
	if trimmed == "" || strings.IndexByte(trimmed, 0) != -1 {
		return "", fmt.Errorf("invalid path")
	}
	var wsDir string
	if e.goals != nil {
		acct, conv := TaskScopeFromContext(ctx)
		wsDir = e.goals.WorkspaceDir(acct, conv)
		trimmed = ExpandWorkspaceEnv(trimmed, wsDir)
	}
	rawAbs, err := filepath.Abs(expandHome(trimmed))
	if err != nil {
		return "", fmt.Errorf("failed to resolve path: %w", err)
	}
	resolved, err := resolvePathSafely(trimmed)
	if err != nil {
		return "", err
	}
	if isSensitivePath(rawAbs, resolved) {
		return "", fmt.Errorf("access to sensitive path is not allowed: %s", rawPath)
	}
	if wsDir != "" {
		wsResolved := resolvePathBestEffort(wsDir)
		if isPathWithin(wsResolved, resolved) {
			return resolved, nil
		}
	}
	folders := e.cfg.CloneConnectedFolders()
	if len(folders) == 0 {
		return "", fmt.Errorf("cannot access files because ConnectedFolders is not configured")
	}
	for _, folder := range folders {
		if strings.TrimSpace(folder) == "" {
			continue
		}
		rootResolved := resolvePathBestEffort(folder)
		if isPathWithin(rootResolved, resolved) {
			return resolved, nil
		}
	}
	return "", fmt.Errorf("access to path outside connected folders is not allowed: %s", rawPath)
}

func readRegularFileLimited(path string, maxBytes int64) ([]byte, error) {
	f, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	defer f.Close()

	fi, err := f.Stat()
	if err != nil {
		return nil, err
	}
	if !fi.Mode().IsRegular() {
		return nil, fmt.Errorf("only regular files can be read: %s", path)
	}
	if fi.Size() > maxBytes {
		return nil, fmt.Errorf("file size exceeds maximum limit (%d bytes): %d bytes", maxBytes, fi.Size())
	}
	data, err := io.ReadAll(io.LimitReader(f, maxBytes+1))
	if err != nil {
		return nil, err
	}
	if int64(len(data)) > maxBytes {
		return nil, fmt.Errorf("file size exceeds maximum limit (%d bytes)", maxBytes)
	}
	return data, nil
}

func readLimitedBody(r io.Reader, maxBytes int64) ([]byte, error) {
	data, err := io.ReadAll(io.LimitReader(r, maxBytes+1))
	if err != nil {
		return nil, err
	}
	if int64(len(data)) > maxBytes {
		return nil, fmt.Errorf("response body size exceeds maximum limit (%d bytes)", maxBytes)
	}
	return data, nil
}

func (e *Executor) toolReadFile(args map[string]any) (map[string]any, error) {
	return e.toolReadFileCtx(context.Background(), args)
}

func (e *Executor) toolReadFileCtx(ctx context.Context, args map[string]any) (map[string]any, error) {
	p, err := e.validatePathInWorkspaceCtx(ctx, strArg(args, "path", "AbsolutePath"))
	if err != nil {
		return nil, err
	}
	data, err := readRegularFileLimited(p, maxReadFileBytes)
	if err != nil {
		return nil, err
	}
	return toolReadFileFromData(data, args), nil
}

func toolReadFileFromData(data []byte, args map[string]any) map[string]any {
	lines := strings.Split(string(data), "\n")
	totalLines := len(lines)

	startLine := intArg(args, 1, "start_line", "StartLine")
	if startLine < 1 {
		startLine = 1
	}
	endLine := intArg(args, totalLines, "end_line", "EndLine")
	limit := intArg(args, 800, "limit")
	if endLine <= 0 || endLine > totalLines {
		endLine = totalLines
	}
	if startLine > totalLines {
		return map[string]any{
			"content":     "",
			"total_lines": totalLines,
			"start_line":  startLine,
			"end_line":    totalLines,
			"truncated":   false,
		}
	}
	truncated := false
	if endLine-startLine+1 > limit {
		endLine = startLine + limit - 1
		truncated = true
	}
	slice := strings.Join(lines[startLine-1:endLine], "\n")
	return map[string]any{
		"content":     slice,
		"total_lines": totalLines,
		"start_line":  startLine,
		"end_line":    endLine,
		"truncated":   truncated,
	}
}

func isMultimodalBinary(mimeType, fileName string, data []byte) bool {
	ft := scotty.ClassifyFileType(mimeType, fileName)
	switch ft {
	case scotty.FileTypeImage, scotty.FileTypeVideo, scotty.FileTypeAudio,
		scotty.FileTypePDF, scotty.FileTypeZip, scotty.FileTypeExcel,
		scotty.FileTypeWord, scotty.FileTypePowerPoint, scotty.FileTypeODT, scotty.FileTypeHWP:
		return true
	}
	return bytes.IndexByte(data, 0) != -1
}

func (e *Executor) toolViewFile(ctx context.Context, args map[string]any) (map[string]any, []scotty.BlobAttachment, string, error) {
	p, err := e.validatePathInWorkspaceCtx(ctx, strArg(args, "path", "AbsolutePath"))
	if err != nil {
		return nil, nil, "", err
	}
	data, err := readRegularFileLimited(p, maxReadFileBytes)
	if err != nil {
		return nil, nil, "", err
	}
	mimeType := scotty.DetectMimeType(p, data)
	fileName := filepath.Base(p)

	// Return text/code/config files directly from the already-read buffer to avoid duplicate disk I/O.
	if !isMultimodalBinary(mimeType, fileName, data) {
		return toolReadFileFromData(data, args), nil, "", nil
	}

	token, err := e.authMgr.AccessToken(ctx)
	if err != nil {
		return nil, nil, "", err
	}
	blob, err := e.uploader.Upload(ctx, token, fileName, mimeType, data, scotty.FileSourceToolGenerated)
	if err != nil {
		return nil, nil, "", err
	}
	res := map[string]any{
		"status":    "attached",
		"path":      p,
		"mime_type": mimeType,
		"size":      len(data),
	}
	return res, []scotty.BlobAttachment{*blob}, "", nil
}

func (e *Executor) afterFileEdit(ctx context.Context, p, before, after string) {
	acct, conv := TaskScopeFromContext(ctx)
	if e.goals != nil && e.goals.IsScopePlannerTaskFile(acct, conv, p) {
		if _, err := e.goals.MergeTaskMarkdown(acct, conv, after); err != nil {
			fmt.Fprintf(os.Stderr, "[tools] MergeTaskMarkdown failed for %s: %v\n", p, err)
		}
		return
	}
	if e.diffs != nil {
		e.diffs.Record(acct, conv, p, before, after)
	}
}

func (e *Executor) toolWriteFile(args map[string]any) (map[string]any, error) {
	return e.toolWriteFileCtx(context.Background(), args)
}

func (e *Executor) toolWriteFileCtx(ctx context.Context, args map[string]any) (map[string]any, error) {
	p, err := e.validatePathInWorkspaceCtx(ctx, strArg(args, "path", "TargetFile", "AbsolutePath"))
	if err != nil {
		return nil, err
	}
	content := strArg(args, "content", "Content")
	var before string
	if prev, rerr := readRegularFileLimited(p, maxReadFileBytes); rerr == nil {
		before = string(prev)
	}
	if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
		return nil, err
	}
	if err := os.WriteFile(p, []byte(content), 0o644); err != nil {
		return nil, err
	}
	e.afterFileEdit(ctx, p, before, content)
	return map[string]any{
		"success":       true,
		"path":          p,
		"bytes_written": len(content),
	}, nil
}

func existingFilePerm(p string) os.FileMode {
	if fi, err := os.Stat(p); err == nil {
		if perm := fi.Mode().Perm(); perm != 0 {
			return perm
		}
	}
	return 0o644
}

func (e *Executor) toolReplaceFileContent(args map[string]any) (map[string]any, error) {
	return e.toolReplaceFileContentCtx(context.Background(), args)
}

func (e *Executor) toolReplaceFileContentCtx(ctx context.Context, args map[string]any) (map[string]any, error) {
	p, err := e.validatePathInWorkspaceCtx(ctx, strArg(args, "path", "TargetFile"))
	if err != nil {
		return nil, err
	}
	oldStr := strArg(args, "old_str", "TargetContent")
	newStr := strArg(args, "new_str", "ReplacementContent")
	if oldStr == "" {
		return nil, fmt.Errorf("cannot replace because old_str is empty")
	}
	data, err := readRegularFileLimited(p, maxReadFileBytes)
	if err != nil {
		return nil, err
	}
	text := string(data)
	if !strings.Contains(text, oldStr) {
		return nil, fmt.Errorf("old_str not found in file: %s", p)
	}
	diffStr := formatUnifiedEditDiff([]editSnippet{computeEditSnippet(text, oldStr, newStr)})
	updated := strings.Replace(text, oldStr, newStr, 1)
	if err := os.WriteFile(p, []byte(updated), existingFilePerm(p)); err != nil {
		return nil, err
	}
	e.afterFileEdit(ctx, p, text, updated)
	return map[string]any{"success": true, "path": p, "diff": diffStr}, nil
}

func (e *Executor) toolMultiReplaceFileContent(args map[string]any) (map[string]any, error) {
	return e.toolMultiReplaceFileContentCtx(context.Background(), args)
}

func (e *Executor) toolMultiReplaceFileContentCtx(ctx context.Context, args map[string]any) (map[string]any, error) {
	p, err := e.validatePathInWorkspaceCtx(ctx, strArg(args, "path", "TargetFile"))
	if err != nil {
		return nil, err
	}
	chunks, _ := args["replacement_chunks"].([]any)
	if len(chunks) == 0 {
		chunks, _ = args["ReplacementChunks"].([]any)
	}
	if len(chunks) == 0 {
		for _, key := range []string{"ReplacementChunks", "replacement_chunks"} {
			if s, ok := args[key].(string); ok {
				trimmed := strings.TrimSpace(s)
				if strings.HasPrefix(trimmed, "[") {
					if err := json.Unmarshal([]byte(trimmed), &chunks); err != nil {
						return nil, fmt.Errorf("invalid %s JSON: %w", key, err)
					}
					if len(chunks) > 0 {
						break
					}
				}
			}
		}
	}
	data, err := readRegularFileLimited(p, maxReadFileBytes)
	if err != nil {
		return nil, err
	}
	beforeText := string(data)
	text := beforeText
	applied := 0
	var skipped []int
	var edits []editSnippet
	for i, c := range chunks {
		cm, ok := c.(map[string]any)
		if !ok {
			skipped = append(skipped, i)
			continue
		}
		oldStr := strArg(cm, "old_str", "TargetContent")
		newStr := strArg(cm, "new_str", "ReplacementContent")
		if oldStr != "" && strings.Contains(text, oldStr) {
			edits = append(edits, computeEditSnippet(text, oldStr, newStr))
			text = strings.Replace(text, oldStr, newStr, 1)
			applied++
		} else {
			skipped = append(skipped, i)
		}
	}
	if applied > 0 {
		if err := os.WriteFile(p, []byte(text), existingFilePerm(p)); err != nil {
			return nil, err
		}
		e.afterFileEdit(ctx, p, beforeText, text)
	}
	diffStr := formatUnifiedEditDiff(edits)
	out := map[string]any{
		"success":       applied > 0 || len(chunks) == 0,
		"path":          p,
		"applied_edits": applied,
		"diff":          diffStr,
	}
	if len(skipped) > 0 {
		out["skipped_count"] = len(skipped)
		out["skipped_indices"] = skipped
	}
	return out, nil
}

func (e *Executor) toolListDirectory(args map[string]any) (map[string]any, error) {
	return e.toolListDirectoryCtx(context.Background(), args)
}
