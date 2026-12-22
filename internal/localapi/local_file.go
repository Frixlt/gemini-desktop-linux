package localapi

import (
	"errors"
	"fmt"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"strings"
)

const (
	maxLocalPreviewBytes = 10 << 20 // 10 MiB
	maxLocalRawBytes     = 50 << 20 // 50 MiB
)

type patchSubagentMetaRequest struct {
	ParentConversationID string `json:"parent_conversation_id,omitempty"`
	Role                 string `json:"role,omitempty"`
	Wave                 string `json:"wave,omitempty"`
	Status               string `json:"status,omitempty"`
	IsMCP                bool   `json:"is_mcp,omitempty"`
	MarkRead             bool   `json:"mark_read,omitempty"`
}

func (s *Server) handlePatchSubagentMeta(w http.ResponseWriter, r *http.Request) {
	id := strings.TrimSpace(r.PathValue("id"))
	if id == "" {
		writeError(w, http.StatusBadRequest, fmt.Errorf("conversation id is required"))
		return
	}
	var req patchSubagentMetaRequest
	if err := decodeJSONBody(w, r, &req); err != nil {
		writeDecodeError(w, err)
		return
	}
	if s.store != nil {
		if err := s.store.UpsertSubagentMeta(id, SubagentMeta{
			ParentID: req.ParentConversationID,
			Role:     req.Role,
			Wave:     req.Wave,
			Status:   req.Status,
			IsMCP:    req.IsMCP,
		}); err != nil {
			writeError(w, http.StatusInternalServerError, err)
			return
		}
		if req.MarkRead {
			_ = s.store.SetUnreadOverride(id, false)
		}
	}
	writeJSON(w, http.StatusOK, map[string]any{"ok": true})
}

func isSensitiveLocalPath(absPath string) bool {
	home, _ := os.UserHomeDir()
	clean := filepath.Clean(absPath)
	if home != "" {
		sensitive := []string{
			filepath.Join(home, ".ssh"),
			filepath.Join(home, ".gnupg"),
			filepath.Join(home, ".aws"),
			filepath.Join(home, ".config", "gemini-remote"),
			filepath.Join(home, ".config", "gcloud"),
			filepath.Join(home, ".kube"),
			filepath.Join(home, ".docker"),
			filepath.Join(home, ".netrc"),
			filepath.Join(home, ".git-credentials"),
			filepath.Join(home, ".local", "share", "keyrings"),
		}
		if xdg := strings.TrimSpace(os.Getenv("XDG_CONFIG_HOME")); xdg != "" {
			sensitive = append(sensitive,
				filepath.Join(xdg, "gemini-remote"),
				filepath.Join(xdg, "gcloud"),
			)
		}
		if xdgData := strings.TrimSpace(os.Getenv("XDG_DATA_HOME")); xdgData != "" {
			sensitive = append(sensitive, filepath.Join(xdgData, "keyrings"))
		}
		for _, dir := range sensitive {
			if clean == dir || strings.HasPrefix(clean, dir+string(filepath.Separator)) {
				return true
			}
		}
	}
	forbidden := []string{"/etc", "/proc", "/sys", "/dev", "/boot", "/root"}
	for _, dir := range forbidden {
		if clean == dir || strings.HasPrefix(clean, dir+string(filepath.Separator)) {
			return true
		}
	}
	return false
}

func isWithinFolder(absPath, folder string) bool {
	if strings.HasPrefix(folder, "~/") {
		if home, err := os.UserHomeDir(); err == nil {
			folder = filepath.Join(home, folder[2:])
		}
	}
	fa, err := filepath.Abs(folder)
	if err != nil {
		return false
	}
	cleanFolder := filepath.Clean(fa)
	if resolvedFolder, rerr := filepath.EvalSymlinks(cleanFolder); rerr == nil {
		cleanFolder = filepath.Clean(resolvedFolder)
	}
	cleanPath := filepath.Clean(absPath)
	if cleanFolder == string(filepath.Separator) {
		return strings.HasPrefix(cleanPath, string(filepath.Separator))
	}
	return cleanPath == cleanFolder || strings.HasPrefix(cleanPath, cleanFolder+string(filepath.Separator))
}

func defaultAttachmentPreviewRoots() []string {
	var roots []string
	if home, err := os.UserHomeDir(); err == nil && home != "" {
		roots = append(roots,
			filepath.Join(home, "Pictures"),
			filepath.Join(home, "Downloads"),
			filepath.Join(home, "Desktop"),
		)
	}
	uid := os.Getuid()
	if runtimeDir := strings.TrimSpace(os.Getenv("XDG_RUNTIME_DIR")); runtimeDir != "" {
		roots = append(roots, filepath.Join(runtimeDir, fmt.Sprintf("gemini-ui-media-%d", uid)))
	}
	roots = append(roots, filepath.Join(os.TempDir(), fmt.Sprintf("gemini-ui-media-%d", uid)))
	return roots
}

func (s *Server) validateAllowedLocalFile(rawPath string) (string, error) {
	rawPath = strings.TrimSpace(rawPath)
	if rawPath == "" || strings.ContainsRune(rawPath, 0) {
		return "", fmt.Errorf("invalid path")
	}
	if strings.HasPrefix(rawPath, "~/") {
		if home, err := os.UserHomeDir(); err == nil {
			rawPath = filepath.Join(home, rawPath[2:])
		}
	}
	abs, err := filepath.Abs(rawPath)
	if err != nil {
		return "", err
	}
	abs = filepath.Clean(abs)
	// Resolve symlinks on parent directory so symlinked ancestor directories cannot bypass checks.
	checkPath := abs
	if parentResolved, perr := filepath.EvalSymlinks(filepath.Dir(abs)); perr == nil {
		checkPath = filepath.Join(parentResolved, filepath.Base(abs))
	} else if !errors.Is(perr, os.ErrNotExist) {
		return "", fmt.Errorf("failed to resolve path: %w", perr)
	}
	if isSensitiveLocalPath(abs) || isSensitiveLocalPath(checkPath) {
		return "", fmt.Errorf("access to sensitive path denied")
	}

	allowed := false
	if s.cfg != nil {
		for _, f := range s.cfg.CloneConnectedFolders() {
			if isWithinFolder(checkPath, f) {
				allowed = true
				break
			}
		}
	}
	if !allowed {
		for _, root := range defaultAttachmentPreviewRoots() {
			if isWithinFolder(checkPath, root) {
				allowed = true
				break
			}
		}
	}
	if !allowed {
		return "", fmt.Errorf("path is outside connected folders")
	}
	return abs, nil
}

func detectLocalMimeType(absPath string, data []byte) string {
	ext := strings.ToLower(filepath.Ext(absPath))
	switch ext {
	case ".svg", ".svgz":
		return "image/svg+xml"
	case ".avif":
		return "image/avif"
	case ".heic", ".heif":
		return "image/heic"
	case ".ico":
		return "image/x-icon"
	case ".tif", ".tiff":
		return "image/tiff"
	}
	ct := http.DetectContentType(data)
	if ct != "" && ct != "application/octet-stream" {
		return ct
	}
	switch ext {
	case ".png":
		return "image/png"
	case ".jpg", ".jpeg":
		return "image/jpeg"
	case ".webp":
		return "image/webp"
	case ".gif":
		return "image/gif"
	case ".bmp":
		return "image/bmp"
	case ".pdf":
		return "application/pdf"
	default:
		return "application/octet-stream"
	}
}

func (s *Server) handleGetLocalFile(w http.ResponseWriter, r *http.Request) {
	rawPath := r.URL.Query().Get("path")
	mode := strings.TrimSpace(r.URL.Query().Get("mode"))
	if mode == "" {
		mode = "preview"
	}
	if mode != "preview" && mode != "thumb" && mode != "raw" {
		writeError(w, http.StatusBadRequest, fmt.Errorf("unsupported mode: %s", mode))
		return
	}

	absPath, err := s.validateAllowedLocalFile(rawPath)
	if err != nil {
		writeError(w, http.StatusForbidden, err)
		return
	}

	// TOCTOU-safe open: Lstat (reject symlinks & non-regular) -> Open -> Stat -> SameFile.
	lfi, err := os.Lstat(absPath)
	if err != nil {
		if os.IsNotExist(err) {
			writeError(w, http.StatusNotFound, fmt.Errorf("file not found"))
			return
		}
		writeError(w, http.StatusForbidden, err)
		return
	}
	if lfi.Mode()&os.ModeSymlink != 0 || !lfi.Mode().IsRegular() {
		writeError(w, http.StatusForbidden, fmt.Errorf("only regular non-symlink files are allowed"))
		return
	}

	limit := int64(maxLocalPreviewBytes)
	if mode == "raw" {
		limit = maxLocalRawBytes
	}
	if lfi.Size() > limit {
		writeError(w, http.StatusRequestEntityTooLarge, fmt.Errorf("file exceeds size limit (%d bytes)", limit))
		return
	}

	cacheMode := mode
	if cacheMode == "thumb" {
		cacheMode = "preview"
	}
	cacheKey := fmt.Sprintf("local:%s:%d:%d:%s", absPath, lfi.Size(), lfi.ModTime().UnixNano(), cacheMode)
	if s.imgCache != nil && mode != "raw" {
		if data, ct, ok := s.imgCache.Get(cacheKey); ok {
			w.Header().Set("Content-Type", ct)
			w.Header().Set("X-Content-Type-Options", "nosniff")
			w.Header().Set("Cache-Control", "private, max-age=60")
			w.WriteHeader(http.StatusOK)
			_, _ = w.Write(data)
			return
		}
	}

	f, err := os.Open(absPath)
	if err != nil {
		writeError(w, http.StatusForbidden, err)
		return
	}
	defer f.Close()

	fi, err := f.Stat()
	if err != nil || !os.SameFile(lfi, fi) || !fi.Mode().IsRegular() {
		writeError(w, http.StatusForbidden, fmt.Errorf("file changed during open"))
		return
	}

	data, err := io.ReadAll(io.LimitReader(f, limit+1))
	if err != nil {
		writeError(w, http.StatusInternalServerError, err)
		return
	}
	if int64(len(data)) > limit {
		writeError(w, http.StatusRequestEntityTooLarge, fmt.Errorf("file exceeds size limit"))
		return
	}

	mimeType := detectLocalMimeType(absPath, data)
	cacheControl := "private, no-store"
	if mode == "preview" || mode == "thumb" {
		safeCT := sanitizeImageContentType(mimeType)
		if safeCT == "" || safeCT == "application/octet-stream" || !strings.HasPrefix(safeCT, "image/") {
			writeError(w, http.StatusUnsupportedMediaType, fmt.Errorf("unsupported preview media type: %s", mimeType))
			return
		}
		if s.imgCache != nil {
			s.imgCache.Put(cacheKey, data, safeCT)
		}
		w.Header().Set("Content-Type", safeCT)
		cacheControl = "private, max-age=60"
	} else {
		if strings.Contains(strings.ToLower(mimeType), "html") || strings.Contains(strings.ToLower(mimeType), "svg") {
			mimeType = "application/octet-stream"
			w.Header().Set("Content-Disposition", "attachment")
		}
		w.Header().Set("Content-Type", mimeType)
	}

	w.Header().Set("X-Content-Type-Options", "nosniff")
	w.Header().Set("Cache-Control", cacheControl)
	w.WriteHeader(http.StatusOK)
	_, _ = w.Write(data)
}
