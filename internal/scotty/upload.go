package scotty

import (
	"bytes"
	"context"
	"crypto/tls"
	"errors"
	"fmt"
	"io"
	"mime"
	"net"
	"net/http"
	"net/url"
	"path/filepath"
	"strconv"
	"strings"
	"time"
	"github.com/sam/gemini-remote-linux/internal/config"
)

const (
	UploadEndpoint = "https://push.clients6.google.com/upload/"
	PushID         = "feeds/mcudyrk2a4khkz"
	TenantID       = "bard-storage"

	maxUploadAttempts = 3
)

// FileSource enum (assistant.mobile.robin.FileSource)
const (
	FileSourceUserUploaded    int32 = 1  // User-uploaded file or screenshot attachment
	FileSourceToolGenerated   int32 = 2  // view_file attachment
	FileSourceScreenContext   int32 = 9  // Screen-sharing context
	FileSourceRobinAutomation int32 = 17 // 0x11: ui_control screenshot attachment
)

// FileType enum (assistant.mobile.robin.FileType)
const (
	FileTypeUnspecified int32 = 0
	FileTypeImage       int32 = 1
	FileTypeVideo       int32 = 2
	FileTypeText        int32 = 3
	FileTypeAudio       int32 = 4
	FileTypeJSON        int32 = 5
	FileTypeSheet       int32 = 6
	FileTypeExcel       int32 = 7
	FileTypeGDoc        int32 = 8
	FileTypeZip         int32 = 9
	FileTypeWord        int32 = 10
	FileTypePDF         int32 = 11
	FileTypePowerPoint  int32 = 12
	FileTypeGSlide      int32 = 13
	FileTypeODT         int32 = 14
	FileTypeHWP         int32 = 15
	FileTypeCode        int32 = 16
)

// BlobAttachment maps to the UserQueryAttachment.Blob message.
type BlobAttachment struct {
	BlobID     string
	FileType   int32
	MimeType   string
	FileSource int32
	Name       string
}

// Uploader implements the same Scotty upload protocol as FileUploadServiceImpl.
type Uploader struct {
	httpClient *http.Client
}

func NewUploader() *Uploader {
	var rt http.RoundTripper
	if _, ok := http.DefaultTransport.(*http.Transport); !ok && http.DefaultTransport != nil {
		rt = http.DefaultTransport
	} else {
		rt = &http.Transport{
			Proxy: config.ProxyFunc(),
			DialContext: (&net.Dialer{
				Timeout:   20 * time.Second,
				KeepAlive: 30 * time.Second,
			}).DialContext,
			TLSClientConfig: &tls.Config{
				MinVersion: tls.VersionTLS12,
				NextProtos: []string{"http/1.1"},
			},
			ForceAttemptHTTP2:     false,
			MaxIdleConns:          8,
			MaxIdleConnsPerHost:   4,
			IdleConnTimeout:       90 * time.Second,
			TLSHandshakeTimeout:   25 * time.Second,
			ResponseHeaderTimeout: 30 * time.Second,
		}
	}
	return &Uploader{
		httpClient: &http.Client{
			Timeout:       90 * time.Second,
			Transport:     rt,
			CheckRedirect: checkUploadRedirect,
		},
	}
}

func isTransientUploadError(err error) bool {
	if err == nil {
		return false
	}
	if errors.Is(err, context.Canceled) {
		return false
	}
	var netErr net.Error
	if errors.As(err, &netErr) && netErr.Timeout() {
		return true
	}
	if errors.Is(err, io.EOF) || errors.Is(err, io.ErrUnexpectedEOF) {
		return true
	}
	msg := strings.ToLower(err.Error())
	return strings.Contains(msg, "tls handshake timeout") ||
		strings.Contains(msg, "connection reset") ||
		strings.Contains(msg, "broken pipe") ||
		strings.Contains(msg, "eof") ||
		strings.Contains(msg, "server closed idle connection")
}

func (u *Uploader) doWithRetry(ctx context.Context, buildReq func() (*http.Request, error)) (*http.Response, error) {
	var lastErr error
	for attempt := 0; attempt < maxUploadAttempts; attempt++ {
		if ctx.Err() != nil {
			return nil, ctx.Err()
		}
		req, err := buildReq()
		if err != nil {
			return nil, err
		}
		resp, err := u.httpClient.Do(req)
		if err == nil {
			return resp, nil
		}
		lastErr = err
		if attempt+1 >= maxUploadAttempts || !isTransientUploadError(err) || ctx.Err() != nil {
			return nil, err
		}
		u.CloseIdleConnections()
		backoff := time.Duration(attempt+1) * 500 * time.Millisecond
		select {
		case <-time.After(backoff):
		case <-ctx.Done():
			return nil, ctx.Err()
		}
	}
	return nil, lastErr
}

// CloseIdleConnections flushes pooled upload connections after proxy changes.
func (u *Uploader) CloseIdleConnections() {
	if u != nil && u.httpClient != nil {
		u.httpClient.CloseIdleConnections()
	}
}

func isAllowedUploadHost(host string) bool {
	h := strings.ToLower(strings.TrimSpace(host))
	if h == "" {
		return false
	}
	return h == "google.com" || strings.HasSuffix(h, ".google.com") ||
		h == "googleapis.com" || strings.HasSuffix(h, ".googleapis.com")
}

func validateUploadURL(rawURL string) error {
	parsed, err := url.Parse(strings.TrimSpace(rawURL))
	if err != nil {
		return fmt.Errorf("Scotty upload URL parse error: %w", err)
	}
	if !strings.EqualFold(parsed.Scheme, "https") {
		return fmt.Errorf("disallowed Scotty upload URL scheme: %s", parsed.Scheme)
	}
	if !isAllowedUploadHost(parsed.Hostname()) {
		return fmt.Errorf("disallowed Scotty upload host: %s", parsed.Hostname())
	}
	return nil
}

func checkUploadRedirect(req *http.Request, via []*http.Request) error {
	if len(via) >= 5 {
		return fmt.Errorf("Scotty upload redirect limit exceeded")
	}
	if !strings.EqualFold(req.URL.Scheme, "https") || !isAllowedUploadHost(req.URL.Hostname()) {
		req.Header.Del("Authorization")
		return fmt.Errorf("disallowed Scotty redirect target: %s", req.URL.Hostname())
	}
	if len(via) > 0 && !strings.EqualFold(req.URL.Hostname(), via[len(via)-1].URL.Hostname()) {
		req.Header.Del("Authorization")
	}
	return nil
}

// sanitizeUploadFileName cleans a filename for the Scotty start payload.
func sanitizeUploadFileName(fileName string) string {
	clean := strings.TrimSpace(fileName)
	clean = strings.Map(func(r rune) rune {
		if r == '\r' || r == '\n' || r == 0 || r < 0x20 {
			return -1
		}
		return r
	}, clean)
	clean = strings.TrimSpace(filepath.Base(clean))
	if clean == "" || clean == "." || clean == string(filepath.Separator) {
		return "file"
	}
	return clean
}

// normalizeMimeType strips optional parameters (e.g. "; charset=utf-8") and lowercases the media type.
func normalizeMimeType(mimeType string) string {
	m := strings.TrimSpace(mimeType)
	if m == "" {
		return ""
	}
	if mediaType, _, err := mime.ParseMediaType(m); err == nil && mediaType != "" {
		return strings.ToLower(mediaType)
	}
	if idx := strings.IndexByte(m, ';'); idx >= 0 {
		m = m[:idx]
	}
	return strings.ToLower(strings.TrimSpace(m))
}

// Upload uploads file bytes to the Scotty server and returns the blob_id.
func (u *Uploader) Upload(ctx context.Context, accessToken, fileName, mimeType string, data []byte, fileSource int32) (*BlobAttachment, error) {
	accessToken = strings.TrimSpace(accessToken)
	if accessToken == "" {
		return nil, fmt.Errorf("Scotty upload failed: empty access token")
	}
	if len(data) == 0 {
		return nil, fmt.Errorf("Scotty upload failed: cannot upload empty file (0 bytes)")
	}
	fileName = sanitizeUploadFileName(fileName)
	mimeType = normalizeMimeType(mimeType)
	if mimeType == "" {
		mimeType = DetectMimeType(fileName, data)
	}

	// Step 1: Start resumable upload session
	startResp, err := u.doWithRetry(ctx, func() (*http.Request, error) {
		startReq, reqErr := http.NewRequestWithContext(ctx, http.MethodPost, UploadEndpoint, strings.NewReader("File name: "+fileName))
		if reqErr != nil {
			return nil, reqErr
		}
		startReq.Header.Set("Authorization", "Bearer "+accessToken)
		startReq.Header.Set("Push-ID", PushID)
		startReq.Header.Set("X-Tenant-Id", TenantID)
		startReq.Header.Set("X-Goog-Upload-Protocol", "resumable")
		startReq.Header.Set("X-Goog-Upload-Command", "start")
		startReq.Header.Set("X-Goog-Upload-Content-Length", strconv.Itoa(len(data)))
		startReq.Header.Set("X-Goog-Upload-Content-Type", mimeType)
		startReq.Header.Set("X-Goog-Upload-Header-Content-Length", strconv.Itoa(len(data)))
		startReq.Header.Set("X-Goog-Upload-Header-Content-Type", mimeType)
		startReq.Header.Set("Content-Type", "application/x-www-form-urlencoded;charset=utf-8")
		return startReq, nil
	})
	if err != nil {
		return nil, fmt.Errorf("Scotty upload start failed: %w", err)
	}

	uploadURL := startResp.Header.Get("X-Goog-Upload-URL")
	if startResp.StatusCode != http.StatusOK || uploadURL == "" {
		body, _ := io.ReadAll(io.LimitReader(startResp.Body, 4096))
		startResp.Body.Close()
		return nil, fmt.Errorf("Scotty upload URL request failed (HTTP %d): %s", startResp.StatusCode, string(body))
	}
	_, _ = io.Copy(io.Discard, io.LimitReader(startResp.Body, 4096))
	startResp.Body.Close()

	if err := validateUploadURL(uploadURL); err != nil {
		return nil, err
	}

	// Step 2: Upload bytes and finalize
	upResp, err := u.doWithRetry(ctx, func() (*http.Request, error) {
		upReq, reqErr := http.NewRequestWithContext(ctx, http.MethodPost, uploadURL, bytes.NewReader(data))
		if reqErr != nil {
			return nil, reqErr
		}
		upReq.Header.Set("Authorization", "Bearer "+accessToken)
		upReq.Header.Set("Push-ID", PushID)
		upReq.Header.Set("X-Tenant-Id", TenantID)
		upReq.Header.Set("X-Goog-Upload-Command", "upload, finalize")
		upReq.Header.Set("X-Goog-Upload-Offset", "0")
		upReq.Header.Set("Content-Type", mimeType)
		return upReq, nil
	})
	if err != nil {
		return nil, fmt.Errorf("Scotty upload transfer failed: %w", err)
	}
	defer upResp.Body.Close()
	respBytes, err := io.ReadAll(io.LimitReader(upResp.Body, 64<<10))
	if err != nil {
		return nil, err
	}
	if upResp.StatusCode != http.StatusOK {
		errBody := strings.TrimSpace(string(respBytes))
		if len(errBody) > 512 {
			errBody = errBody[:512] + "..."
		}
		return nil, fmt.Errorf("Scotty upload finalize failed (HTTP %d): %s", upResp.StatusCode, errBody)
	}

	if status := strings.TrimSpace(upResp.Header.Get("X-Goog-Upload-Status")); status != "" && !strings.EqualFold(status, "final") {
		return nil, fmt.Errorf("Scotty upload incomplete (status=%s)", status)
	}

	blobID := strings.TrimSpace(string(respBytes))
	if blobID == "" {
		return nil, fmt.Errorf("Scotty response returned empty blob_id")
	}
	if strings.ContainsAny(blobID, "\r\n \t") || strings.HasPrefix(blobID, "<") || strings.HasPrefix(blobID, "{") || len(blobID) > 4096 {
		return nil, fmt.Errorf("Scotty response returned invalid blob_id")
	}

	return &BlobAttachment{
		BlobID:     blobID,
		FileType:   ClassifyFileType(mimeType, fileName),
		MimeType:   mimeType,
		FileSource: fileSource,
		Name:       fileName,
	}, nil
}

func sniffExtraImageMagic(data []byte) string {
	if len(data) >= 12 && string(data[4:8]) == "ftyp" {
		brand := strings.ToLower(string(data[8:12]))
		switch brand {
		case "heic", "heix", "hevc", "hevx", "mif1", "msf1":
			return "image/heic"
		case "avif", "avis":
			return "image/avif"
		}
	}
	if len(data) >= 4 && ((data[0] == 'I' && data[1] == 'I' && data[2] == 42 && data[3] == 0) ||
		(data[0] == 'M' && data[1] == 'M' && data[2] == 0 && data[3] == 42)) {
		return "image/tiff"
	}
	return ""
}

// UploadOnce uploads in a single HTTP request (half the round trips of Upload).
func (u *Uploader) UploadOnce(ctx context.Context, accessToken, fileName, mimeType string, data []byte, fileSource int32) (*BlobAttachment, error) {
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, UploadEndpoint, bytes.NewReader(data))
	if err != nil {
		return nil, err
	}
	req.Header.Set("Authorization", "Bearer "+accessToken)
	req.Header.Set("Push-ID", PushID)
	req.Header.Set("X-Tenant-Id", TenantID)
	req.Header.Set("X-Goog-Upload-Protocol", "raw")
	req.Header.Set("X-Goog-Upload-File-Name", fileName)
	req.Header.Set("X-Goog-Upload-Header-Content-Type", mimeType)
	req.Header.Set("Content-Type", mimeType)
	resp, err := u.httpClient.Do(req)
	if err != nil {
		return nil, fmt.Errorf("Scotty single upload failed: %w", err)
	}
	defer resp.Body.Close()
	body, err := io.ReadAll(io.LimitReader(resp.Body, 4096))
	if err != nil {
		return nil, err
	}
	blobID := strings.TrimSpace(string(body))
	if resp.StatusCode != http.StatusOK || !strings.HasPrefix(blobID, "/") {
		return nil, fmt.Errorf("Scotty single upload failed (HTTP %d)", resp.StatusCode)
	}
	return &BlobAttachment{
		BlobID:     blobID,
		FileType:   ClassifyFileType(mimeType, fileName),
		MimeType:   mimeType,
		FileSource: fileSource,
		Name:       fileName,
	}, nil
}

func DetectMimeType(fileName string, data []byte) string {
	// Sniff actual magic bytes first for images/PDFs so mismatched temp extensions
	// (e.g. a JPEG/WebP clipboard payload saved as .png) never confuse PixelPusher.
	if len(data) > 0 {
		if extra := sniffExtraImageMagic(data); extra != "" {
			return extra
		}
		sniffed := normalizeMimeType(http.DetectContentType(data))
		switch sniffed {
		case "image/png", "image/jpeg", "image/gif", "image/webp", "image/bmp", "application/pdf":
			return sniffed
		}
	}
	ext := strings.ToLower(filepath.Ext(fileName))
	switch ext {
	case ".heic", ".heif":
		return "image/heic"
	case ".avif":
		return "image/avif"
	case ".webp":
		return "image/webp"
	case ".svg":
		return "image/svg+xml"
	case ".tif", ".tiff":
		return "image/tiff"
	case ".md", ".markdown":
		return "text/markdown"
	case ".rs", ".ts", ".tsx", ".jsx", ".go", ".py", ".sh", ".toml", ".yaml", ".yml":
		return "text/plain"
	}
	if ext != "" {
		if m := mime.TypeByExtension(ext); m != "" {
			if norm := normalizeMimeType(m); norm != "" {
				return norm
			}
		}
	}
	if len(data) > 0 {
		if norm := normalizeMimeType(http.DetectContentType(data)); norm != "" {
			return norm
		}
	}
	return "application/octet-stream"
}

func ClassifyFileType(mimeType, fileName string) int32 {
	m := normalizeMimeType(mimeType)
	ext := strings.ToLower(filepath.Ext(fileName))
	switch {
	case strings.HasPrefix(m, "image/"):
		return FileTypeImage
	case strings.HasPrefix(m, "video/"):
		return FileTypeVideo
	case strings.HasPrefix(m, "audio/"):
		return FileTypeAudio
	case m == "application/pdf" || ext == ".pdf":
		return FileTypePDF
	case m == "application/json" || ext == ".json":
		return FileTypeJSON
	case ext == ".xlsx" || ext == ".xls" || ext == ".csv":
		return FileTypeExcel
	case ext == ".docx" || ext == ".doc":
		return FileTypeWord
	case ext == ".pptx" || ext == ".ppt":
		return FileTypePowerPoint
	case ext == ".odt":
		return FileTypeODT
	case ext == ".hwp" || ext == ".hwpx":
		return FileTypeHWP
	case m == "application/zip" || ext == ".zip":
		return FileTypeZip
	case strings.HasPrefix(m, "text/"):
		return FileTypeText
	default:
		return FileTypeUnspecified
	}
}
