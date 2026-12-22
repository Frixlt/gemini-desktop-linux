package tools

import (
	"context"
	"crypto/rand"
	"fmt"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"strings"
	"unicode/utf8"
)

func (e *Executor) toolExportFromDrive(ctx context.Context, args map[string]any) (map[string]any, error) {
	fileID := strArg(args, "FileId", "file_id", "drive_file_id")
	rawDest := strArg(args, "DestinationPath", "AbsolutePath", "path", "TargetFile", "destination_path")
	mimeType := strArg(args, "MimeType", "mime_type")
	if fileID == "" {
		return nil, fmt.Errorf("Missing required parameter: FileId")
	}
	if mimeType == "" {
		mimeType = "application/pdf"
	}
	destPath, err := e.resolveDriveDestPath(ctx, rawDest, fileID, driveExportExtension(mimeType))
	if err != nil {
		return nil, err
	}
	token, err := e.authMgr.AccessToken(ctx)
	if err != nil {
		return nil, fmt.Errorf("No access token available for Drive operations: %w", err)
	}

	expURL := fmt.Sprintf("https://www.googleapis.com/drive/v3/files/%s/export?mimeType=%s",
		url.PathEscape(fileID), url.QueryEscape(mimeType))
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, expURL, nil)
	if err != nil {
		return nil, err
	}
	req.Header.Set("Authorization", "Bearer "+token)

	resp, err := e.getHTTPClient().Do(req)
	if err != nil {
		return nil, fmt.Errorf("Failed to export file from Drive: %w", err)
	}
	defer resp.Body.Close()
	data, err := readLimitedBody(resp.Body, maxDriveBodyBytes)
	if err != nil {
		return nil, err
	}
	if resp.StatusCode != http.StatusOK {
		return nil, fmt.Errorf("Failed to export file from Drive (HTTP %d): %s", resp.StatusCode, string(data))
	}
	if err := os.MkdirAll(filepath.Dir(destPath), 0o755); err != nil {
		return nil, err
	}
	if err := os.WriteFile(destPath, data, 0o600); err != nil {
		return nil, err
	}
	return map[string]any{
		"success":       true,
		"path":          destPath,
		"mime_type":     mimeType,
		"bytes_written": len(data),
	}, nil
}

func strArg(args map[string]any, keys ...string) string {
	for _, k := range keys {
		if v, ok := args[k].(string); ok && v != "" {
			return v
		}
	}
	return ""
}

func intArg(args map[string]any, def int, keys ...string) int {
	for _, k := range keys {
		switch v := args[k].(type) {
		case float64:
			return int(v)
		case int:
			return v
		case int64:
			return int(v)
		}
	}
	return def
}

func boolArg(args map[string]any, keys ...string) bool {
	for _, k := range keys {
		if v, ok := args[k].(bool); ok {
			return v
		}
	}
	return false
}

func expandHome(p string) string {
	if p == "~" {
		if home, err := os.UserHomeDir(); err == nil {
			return home
		}
		return p
	}
	if strings.HasPrefix(p, "~/") {
		if home, err := os.UserHomeDir(); err == nil {
			return filepath.Join(home, p[2:])
		}
	}
	return p
}

func truncateStr(s string, maxLen int) string {
	// Guard against polluting server conversation context with abnormally long base64/binary lines.
	for _, line := range strings.Split(s, "\n") {
		if len(line) > 4096 && !strings.ContainsAny(line[:4096], " \t") {
			return "[binary/base64 output omitted to prevent conversation context corruption — use view_file or upload_to_drive to view or share files]"
		}
	}
	if maxLen > 16000 {
		maxLen = 16000
	}
	if len(s) <= maxLen {
		return s
	}
	cut := maxLen
	for cut > 0 && !utf8.RuneStart(s[cut]) {
		cut--
	}
	return s[:cut] + "\n...[truncated]"
}

func newShortID() string {
	var b [8]byte
	_, _ = rand.Read(b[:])
	return fmt.Sprintf("cmd_%x", b[:])
}
