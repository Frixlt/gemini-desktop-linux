package tools

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/computeruse"
	"github.com/sam/gemini-remote-linux/internal/cua"
	"github.com/sam/gemini-remote-linux/internal/scotty"
	"io"
	"mime/multipart"
	"net/http"
	"net/textproto"
	"net/url"
	"os"
	"path/filepath"
	"strings"
	"sync"
)

func (e *Executor) uploadCUAScreenshot(ctx context.Context, imgBytes []byte, mimeType string) []scotty.BlobAttachment {
	if len(imgBytes) == 0 || e.authMgr == nil || e.uploader == nil {
		return nil
	}
	if mimeType == "" {
		mimeType = "image/jpeg"
	}
	fileName := "cua_screenshot.jpg"
	if mimeType == "image/png" {
		fileName = "cua_screenshot.png"
	}
	token, err := e.authMgr.AccessToken(ctx)
	if err != nil {
		return nil
	}
	blob, err := e.uploader.UploadOnce(ctx, token, fileName, mimeType, imgBytes, scotty.FileSourceToolGenerated)
	if err != nil && ctx.Err() == nil {
		blob, err = e.uploader.Upload(ctx, token, fileName, mimeType, imgBytes, scotty.FileSourceToolGenerated)
	}
	if err != nil || blob == nil {
		return nil
	}
	return []scotty.BlobAttachment{*blob}
}

func (e *Executor) cuaRunOptions() cua.RunOptions {
	if e == nil || e.cfg == nil {
		return cua.RunOptions{}
	}
	return cua.RunOptions{
		PreferredBrowser:  e.cfg.GetPreferredBrowser(),
		BrowserPermission: e.cfg.GetBrowserPermission(),
	}
}

// runComputerUse executes screen automation tools only after the guard grants permission.
func (e *Executor) runComputerUse(ctx context.Context, sessionID, name string, args map[string]any, skipPostScreenshot bool) (map[string]any, []scotty.BlobAttachment, string, error) {
	if name == "run_applescript" || name == "run_script" {
		return e.toolGranularCUA(ctx, name, args, true)
	}
	if name == "request_take_control" {
		kind := strings.TrimSpace(strArg(args, "kind", "Kind"))
		if kind == "" {
			kind = "other"
		}
		if err := e.computerUse.RequestTakeControl(ctx, sessionID, kind); err != nil && err != computeruse.ErrHandedBack {
			return nil, nil, "", err
		}
		out, attachments, uiState, err := e.runComputerUse(ctx, sessionID, "take_screenshot", map[string]any{}, skipPostScreenshot)
		if err != nil {
			out = map[string]any{"screenshot_error": err.Error()}
		}
		out["status"], out["kind"] = "user_handed_back", kind
		return out, attachments, uiState, nil
	}

	permit, err := e.computerUse.Begin(ctx, sessionID, name, args)
	if err != nil {
		return nil, nil, "", err
	}
	defer permit.Done()
	var (
		out         map[string]any
		attachments []scotty.BlobAttachment
		uiState     string
	)
	switch {
	case name == "ui_control":
		out, attachments, uiState, err = e.toolUIControl(permit.Ctx, args, skipPostScreenshot)
	case permit.LaunchID != "":
		out, attachments, uiState, err = e.toolGranularCUA(permit.Ctx, "launch_desktop", map[string]any{"id": permit.LaunchID}, skipPostScreenshot)
		if out != nil {
			out["action"] = name
		}
	default:
		out, attachments, uiState, err = e.toolGranularCUA(permit.Ctx, name, args, skipPostScreenshot)
	}
	if permit.Ctx.Err() != nil && ctx.Err() == nil {
		if reason := e.computerUse.Interrupted(ctx, sessionID); reason != nil && reason != computeruse.ErrHandedBack {
			return nil, nil, "", reason
		}
		return nil, nil, "", computeruse.ErrCutShort
	}
	return out, attachments, uiState, err
}

// hideBlockedView strips screenshots and redacts UI state when a blocked app is visible.
func (e *Executor) hideBlockedView(ctx context.Context, res *cua.ExecutionResult) {
	if !e.computerUse.ViewAllowed(ctx) {
		res.ScreenshotJPEG, res.UIState = nil, ""
		return
	}
	res.UIState = e.computerUse.RedactUIState(res.UIState)
}

func (e *Executor) toolUIControl(ctx context.Context, args map[string]any, skipPostScreenshot bool) (map[string]any, []scotty.BlobAttachment, string, error) {
	code := strArg(args, "code", "Code")
	res, err := cua.RunUIControlWithOptions(ctx, code, !skipPostScreenshot, e.cuaRunOptions())
	if err != nil {
		return nil, nil, "", err
	}
	e.hideBlockedView(ctx, res)
	attachments := e.uploadCUAScreenshot(ctx, res.ScreenshotJPEG, res.ScreenshotMime)
	return map[string]any{
		"stdout":    res.Stdout,
		"stderr":    res.Stderr,
		"exit_code": res.ExitCode,
	}, attachments, res.UIState, nil
}

// errViewHidden은 화면을 읽는 사이에 보내면 안 되는 앱이 나타났다는 뜻이다.
var errViewHidden = fmt.Errorf("SECURITY_BLOCKED: the screen cannot be read now because a hidden application is visible or the screen is locked. Ask the user and try again")

// toolGranularCUA bridges Gemini.app 1.150.3.1601 granular Computer Use (25 tools) calls
// to the Linux Wayland/X11 CUA backend.
func (e *Executor) toolGranularCUA(ctx context.Context, name string, args map[string]any, skipPostScreenshot bool) (map[string]any, []scotty.BlobAttachment, string, error) {
	switch name {
	case "get_clipboard":
		text, err := cua.GetClipboard(ctx)
		if err != nil {
			return nil, nil, "", err
		}
		return map[string]any{"text": text}, nil, "", nil

	case "set_clipboard":
		text := strArg(args, "Text", "text")
		if err := cua.SetClipboard(ctx, text); err != nil {
			return nil, nil, "", err
		}
		return map[string]any{"success": true, "length": len(text)}, nil, "", nil

	case "read_screen":
		uiState := cua.CollectUIState(ctx)
		if !e.computerUse.ViewAllowed(ctx) {
			return nil, nil, "", errViewHidden
		}
		uiState = e.computerUse.RedactUIState(uiState)
		return map[string]any{"ui_state": uiState}, nil, uiState, nil

	case "read_som":
		elems, uiState := cua.CollectSOMElements(ctx)
		if !e.computerUse.ViewAllowed(ctx) {
			return nil, nil, "", errViewHidden
		}
		return map[string]any{
			"elements": elems,
			"count":    len(elems),
		}, nil, e.computerUse.RedactUIState(uiState), nil

	case "take_screenshot":
		savePath := ""
		if raw := strings.TrimSpace(strArg(args, "save_path", "SavePath", "path")); raw != "" {
			validated, err := e.validatePathInWorkspaceCtx(ctx, raw)
			if err != nil {
				return nil, nil, "", err
			}
			savePath = validated
		}
		imgBytes, mimeType, err := cua.CaptureScreenshotBytes(ctx, savePath)
		if err != nil {
			return nil, nil, "", err
		}
		var (
			uiState string
			reading sync.WaitGroup
		)
		reading.Go(func() { uiState = cua.CollectUIState(ctx) })
		attachments := e.uploadCUAScreenshot(ctx, imgBytes, mimeType)
		reading.Wait()
		if !e.computerUse.ViewAllowed(ctx) {
			uiState = ""
		}
		uiState = e.computerUse.RedactUIState(uiState)
		out := map[string]any{
			"success":   true,
			"mime_type": mimeType,
			"bytes":     len(imgBytes),
		}
		if savePath != "" {
			out["saved_path"] = savePath
		}
		return out, attachments, uiState, nil
	}

	code, err := cua.BuildGranularActionScript(name, args)
	if err != nil {
		return nil, nil, "", err
	}
	res, err := cua.RunUIControlWithOptions(ctx, code, !skipPostScreenshot, e.cuaRunOptions())
	if err != nil {
		return nil, nil, "", err
	}
	e.hideBlockedView(ctx, res)
	if res.ExitCode != 0 {
		msg := strings.TrimSpace(res.Stderr)
		if msg == "" {
			msg = fmt.Sprintf("%s exited with code %d", name, res.ExitCode)
		}
		return nil, nil, res.UIState, fmt.Errorf("%s failed: %s", name, msg)
	}
	attachments := e.uploadCUAScreenshot(ctx, res.ScreenshotJPEG, res.ScreenshotMime)
	return map[string]any{
		"success":   true,
		"action":    name,
		"stdout":    res.Stdout,
		"exit_code": res.ExitCode,
	}, attachments, res.UIState, nil
}

func (e *Executor) toolUploadToDrive(ctx context.Context, args map[string]any) (map[string]any, error) {
	rawPath := strArg(args, "FilePath", "path", "file_path", "AbsolutePath")
	if rawPath == "" {
		return nil, fmt.Errorf("Missing required parameter: FilePath")
	}
	filePath, err := e.validatePathInWorkspaceCtx(ctx, rawPath)
	if err != nil {
		return nil, err
	}
	data, err := readRegularFileLimited(filePath, maxUploadFileBytes)
	if err != nil {
		return nil, err
	}
	if len(data) == 0 {
		return nil, fmt.Errorf("Cannot upload empty (0-byte) file '%s' to Google Drive.", filePath)
	}

	token, err := e.authMgr.AccessToken(ctx)
	if err != nil {
		return nil, fmt.Errorf("No access token available for Drive operations: %w", err)
	}

	fileName := strArg(args, "FileName", "file_name", "name")
	if fileName == "" {
		fileName = filepath.Base(filePath)
	}
	folderID := strArg(args, "ParentFolderId", "FolderId", "folder_id", "parent_folder_id")
	mimeType := scotty.DetectMimeType(filePath, data)

	meta := map[string]any{
		"name": fileName,
	}
	if folderID != "" {
		meta["parents"] = []string{folderID}
	}
	if boolArg(args, "ConvertToWorkspaceFormat", "convert_to_workspace_format") {
		if wsMime := workspaceTargetMimeType(filePath, mimeType); wsMime != "" {
			meta["mimeType"] = wsMime
		}
	}
	metaJSON, _ := json.Marshal(meta)

	var body bytes.Buffer
	mw := multipart.NewWriter(&body)

	metaHdr := make(textproto.MIMEHeader)
	metaHdr.Set("Content-Type", "application/json; charset=UTF-8")
	metaPart, err := mw.CreatePart(metaHdr)
	if err != nil {
		return nil, err
	}
	_, _ = metaPart.Write(metaJSON)

	mediaHdr := make(textproto.MIMEHeader)
	mediaHdr.Set("Content-Type", mimeType)
	mediaPart, err := mw.CreatePart(mediaHdr)
	if err != nil {
		return nil, err
	}
	_, _ = mediaPart.Write(data)
	_ = mw.Close()

	uploadURL := "https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart&fields=id,name,mimeType,webViewLink,webContentLink"
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, uploadURL, &body)
	if err != nil {
		return nil, err
	}
	req.Header.Set("Authorization", "Bearer "+token)
	req.Header.Set("Content-Type", "multipart/related; boundary="+mw.Boundary())

	resp, err := e.getHTTPClient().Do(req)
	if err != nil {
		return nil, fmt.Errorf("Failed to upload file to Drive: %w", err)
	}
	defer resp.Body.Close()
	respBody, _ := io.ReadAll(resp.Body)
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return nil, fmt.Errorf("Failed to upload file to Drive (HTTP %d): %s", resp.StatusCode, string(respBody))
	}

	var parsed struct {
		ID             string `json:"id"`
		Name           string `json:"name"`
		MimeType       string `json:"mimeType"`
		WebViewLink    string `json:"webViewLink"`
		WebContentLink string `json:"webContentLink"`
	}
	if err := json.Unmarshal(respBody, &parsed); err != nil {
		return nil, err
	}
	if parsed.WebViewLink == "" && parsed.ID != "" {
		parsed.WebViewLink = fmt.Sprintf("https://drive.google.com/file/d/%s/view", parsed.ID)
	}
	return map[string]any{
		"success":         true,
		"drive_file_id":   parsed.ID,
		"file_id":         parsed.ID,
		"name":            parsed.Name,
		"mime_type":       parsed.MimeType,
		"web_view_link":   parsed.WebViewLink,
		"drive_url":       parsed.WebViewLink,
		"web_content_url": parsed.WebContentLink,
		"assistant_instruction": fmt.Sprintf(
			"Include this clickable Markdown link in your response so the user can open the file: [%s (View in Google Drive)](%s)",
			parsed.Name, parsed.WebViewLink,
		),
	}, nil
}

func workspaceTargetMimeType(filePath, detectedMime string) string {
	switch strings.ToLower(filepath.Ext(filePath)) {
	case ".docx", ".doc", ".odt", ".rtf", ".txt", ".md":
		return "application/vnd.google-apps.document"
	case ".xlsx", ".xls", ".ods", ".csv", ".tsv":
		return "application/vnd.google-apps.spreadsheet"
	case ".pptx", ".ppt", ".odp":
		return "application/vnd.google-apps.presentation"
	}
	switch detectedMime {
	case "text/csv", "text/tab-separated-values":
		return "application/vnd.google-apps.spreadsheet"
	case "text/plain", "text/markdown", "application/rtf":
		return "application/vnd.google-apps.document"
	}
	return ""
}

func driveExportExtension(mimeType string) string {
	switch strings.ToLower(strings.TrimSpace(mimeType)) {
	case "application/pdf":
		return ".pdf"
	case "application/vnd.openxmlformats-officedocument.wordprocessingml.document":
		return ".docx"
	case "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet":
		return ".xlsx"
	case "application/vnd.openxmlformats-officedocument.presentationml.presentation":
		return ".pptx"
	case "text/csv":
		return ".csv"
	case "text/plain":
		return ".txt"
	case "text/html":
		return ".html"
	default:
		return ".bin"
	}
}

func sanitizeDriveTempName(fileID, ext string) string {
	var sb strings.Builder
	for _, r := range fileID {
		if (r >= 'a' && r <= 'z') || (r >= 'A' && r <= 'Z') || (r >= '0' && r <= '9') || r == '-' || r == '_' {
			sb.WriteRune(r)
		}
		if sb.Len() >= 48 {
			break
		}
	}
	base := sb.String()
	if base == "" {
		base = "drive_file"
	}
	return base + ext
}

func (e *Executor) resolveDriveDestPath(ctx context.Context, rawDest, fileID, defaultExt string) (string, error) {
	if strings.TrimSpace(rawDest) != "" {
		return e.validatePathInWorkspaceCtx(ctx, rawDest)
	}
	dir := filepath.Join(os.TempDir(), "gemini-drive-downloads")
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return "", err
	}
	return filepath.Join(dir, sanitizeDriveTempName(fileID, defaultExt)), nil
}

func (e *Executor) toolDownloadFromDrive(ctx context.Context, args map[string]any) (map[string]any, error) {
	fileID := strArg(args, "FileId", "file_id", "drive_file_id")
	rawDest := strArg(args, "DestinationPath", "AbsolutePath", "path", "TargetFile", "destination_path")
	if fileID == "" {
		return nil, fmt.Errorf("Missing required parameter: FileId")
	}
	destPath, err := e.resolveDriveDestPath(ctx, rawDest, fileID, "")
	if err != nil {
		return nil, err
	}
	token, err := e.authMgr.AccessToken(ctx)
	if err != nil {
		return nil, fmt.Errorf("No access token available for Drive operations: %w", err)
	}

	dlURL := fmt.Sprintf("https://www.googleapis.com/drive/v3/files/%s?alt=media", url.PathEscape(fileID))
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, dlURL, nil)
	if err != nil {
		return nil, err
	}
	req.Header.Set("Authorization", "Bearer "+token)

	resp, err := e.getHTTPClient().Do(req)
	if err != nil {
		return nil, fmt.Errorf("Failed to download file from Drive: %w", err)
	}
	defer resp.Body.Close()
	data, err := readLimitedBody(resp.Body, maxDriveBodyBytes)
	if err != nil {
		return nil, err
	}
	if resp.StatusCode != http.StatusOK {
		return nil, fmt.Errorf("Failed to download file from Drive (HTTP %d): %s", resp.StatusCode, string(data))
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
		"bytes_written": len(data),
	}, nil
}
