package scotty

import (
	"bytes"
	"context"
	"io"
	"net/http"
	"strings"
	"sync/atomic"
	"testing"
)

type roundTripFunc func(*http.Request) (*http.Response, error)

func (f roundTripFunc) RoundTrip(req *http.Request) (*http.Response, error) {
	return f(req)
}

type trackingBody struct {
	reader io.Reader
	closed atomic.Bool
	readN  atomic.Int64
}

func (b *trackingBody) Read(p []byte) (int, error) {
	n, err := b.reader.Read(p)
	b.readN.Add(int64(n))
	return n, err
}

func (b *trackingBody) Close() error {
	b.closed.Store(true)
	return nil
}

func TestUploaderTwoStepProtocolAndBodyDrain(t *testing.T) {
	startBody := &trackingBody{reader: strings.NewReader("ok-start-payload")}
	var step int
	var gotStartAuth, gotUploadAuth string
	var gotUploadBody []byte
	var startClosedBeforeStep2 bool

	uploader := &Uploader{
		httpClient: &http.Client{
			Transport: roundTripFunc(func(req *http.Request) (*http.Response, error) {
				step++
				switch step {
				case 1:
					if req.URL.String() != UploadEndpoint {
						t.Fatalf("step 1 URL mismatch: %s", req.URL.String())
					}
					if req.Header.Get("X-Goog-Upload-Command") != "start" {
						t.Fatalf("step 1 command header missing: %q", req.Header.Get("X-Goog-Upload-Command"))
					}
					gotStartAuth = req.Header.Get("Authorization")
					hdr := make(http.Header)
					hdr.Set("X-Goog-Upload-URL", "https://upload.googleapis.com/upload/session-123")
					return &http.Response{
						StatusCode: http.StatusOK,
						Header:     hdr,
						Body:       startBody,
					}, nil
				case 2:
					startClosedBeforeStep2 = startBody.closed.Load()
					if req.URL.String() != "https://upload.googleapis.com/upload/session-123" {
						t.Fatalf("step 2 URL mismatch: %s", req.URL.String())
					}
					if req.Header.Get("X-Goog-Upload-Command") != "upload, finalize" {
						t.Fatalf("step 2 command header missing: %q", req.Header.Get("X-Goog-Upload-Command"))
					}
					gotUploadAuth = req.Header.Get("Authorization")
					gotUploadBody, _ = io.ReadAll(req.Body)
					return &http.Response{
						StatusCode: http.StatusOK,
						Header:     make(http.Header),
						Body:       io.NopCloser(strings.NewReader("  blob_xyz_999 \n")),
					}, nil
				default:
					t.Fatalf("unexpected extra HTTP call: %d", step)
					return nil, nil
				}
			}),
			CheckRedirect: checkUploadRedirect,
		},
	}

	payload := []byte("hello scotty payload")
	att, err := uploader.Upload(context.Background(), "tok-abc", "notes.txt", "", payload, FileSourceToolGenerated)
	if err != nil {
		t.Fatalf("Upload failed: %v", err)
	}
	if !startClosedBeforeStep2 {
		t.Fatal("step 1 response body was not closed before step 2 started")
	}
	if startBody.readN.Load() == 0 {
		t.Fatal("step 1 response body was not drained for connection reuse")
	}
	if gotStartAuth != "Bearer tok-abc" || gotUploadAuth != "Bearer tok-abc" {
		t.Fatalf("Authorization header mismatch: start=%q upload=%q", gotStartAuth, gotUploadAuth)
	}
	if !bytes.Equal(gotUploadBody, payload) {
		t.Fatalf("step 2 upload body mismatch: got=%q want=%q", gotUploadBody, payload)
	}
	if att.BlobID != "blob_xyz_999" || att.FileType != FileTypeText || att.FileSource != FileSourceToolGenerated || att.Name != "notes.txt" {
		t.Fatalf("returned BlobAttachment mismatch: %+v", att)
	}
}

func TestUploaderBlocksUntrustedUploadURL(t *testing.T) {
	badURLs := []string{
		"http://push.clients6.google.com/upload/insecure",
		"https://evil.example.com/steal",
		"https://google.com.evil.test/upload",
		"https://googleapis.com.attacker.io/upload",
		"https://127.0.0.1/upload",
		"file:///etc/passwd",
	}

	for _, badURL := range badURLs {
		var calls atomic.Int32
		uploader := &Uploader{
			httpClient: &http.Client{
				Transport: roundTripFunc(func(req *http.Request) (*http.Response, error) {
					n := calls.Add(1)
					if n > 1 {
						t.Errorf("step 2 upload request was sent to untrusted URL (%s)", badURL)
					}
					hdr := make(http.Header)
					hdr.Set("X-Goog-Upload-URL", badURL)
					return &http.Response{
						StatusCode: http.StatusOK,
						Header:     hdr,
						Body:       io.NopCloser(strings.NewReader("")),
					}, nil
				}),
				CheckRedirect: checkUploadRedirect,
			},
		}
		if _, err := uploader.Upload(context.Background(), "tok", "a.txt", "text/plain", []byte("x"), 1); err == nil {
			t.Fatalf("untrusted uploadURL was not blocked: %q", badURL)
		}
		if calls.Load() != 1 {
			t.Fatalf("unexpected call after step 1 for untrusted URL (%s): calls=%d", badURL, calls.Load())
		}
	}
}

func TestCheckUploadRedirectPolicy(t *testing.T) {
	prevReq, _ := http.NewRequest(http.MethodPost, "https://push.clients6.google.com/upload/", nil)

	// Strip Authorization header when redirecting to another allowed Google host
	crossGoogleReq, _ := http.NewRequest(http.MethodPost, "https://upload.googleapis.com/session", nil)
	crossGoogleReq.Header.Set("Authorization", "Bearer secret-tok")
	if err := checkUploadRedirect(crossGoogleReq, []*http.Request{prevReq}); err != nil {
		t.Fatalf("allowed Google host redirect failed: %v", err)
	}
	if got := crossGoogleReq.Header.Get("Authorization"); got != "" {
		t.Fatalf("Authorization header was not stripped on cross-host redirect: %q", got)
	}

	// Block redirect to untrusted external host and strip Authorization header
	evilReq, _ := http.NewRequest(http.MethodPost, "https://evil.example.com/capture", nil)
	evilReq.Header.Set("Authorization", "Bearer secret-tok")
	if err := checkUploadRedirect(evilReq, []*http.Request{prevReq}); err == nil {
		t.Fatal("external host redirect was not blocked")
	}
	if got := evilReq.Header.Get("Authorization"); got != "" {
		t.Fatalf("Authorization header was not stripped on blocked redirect: %q", got)
	}

	// Block unencrypted HTTP redirect
	httpReq, _ := http.NewRequest(http.MethodPost, "http://upload.googleapis.com/session", nil)
	if err := checkUploadRedirect(httpReq, []*http.Request{prevReq}); err == nil {
		t.Fatal("HTTP redirect was not blocked")
	}

	// Block excessive redirect count
	if err := checkUploadRedirect(crossGoogleReq, make([]*http.Request, 5)); err == nil {
		t.Fatal("5 or more redirects were not blocked")
	}
}

func TestDetectMimeTypeAndClassifyFileType(t *testing.T) {
	pngHeader := []byte{0x89, 'P', 'N', 'G', '\r', '\n', 0x1a, '\n', 0, 0, 0, 0}
	if got := DetectMimeType("unknownfile", pngHeader); got != "image/png" {
		t.Fatalf("PNG MIME sniffing failed: got=%q", got)
	}
	if got := DetectMimeType("data.json", nil); got != "application/json" {
		t.Fatalf("JSON extension MIME detection failed: got=%q", got)
	}
	if got := DetectMimeType("noext", nil); got != "application/octet-stream" {
		t.Fatalf("default MIME mismatch for empty data: got=%q", got)
	}

	cases := []struct {
		mime string
		name string
		want int32
	}{
		{"image/png", "a.png", FileTypeImage},
		{"video/mp4", "a.mp4", FileTypeVideo},
		{"audio/mpeg", "a.mp3", FileTypeAudio},
		{"application/pdf", "doc.pdf", FileTypePDF},
		{"application/json", "a.json", FileTypeJSON},
		{"application/zip", "a.zip", FileTypeZip},
		{"application/octet-stream", "sheet.xlsx", FileTypeExcel},
		{"application/octet-stream", "doc.docx", FileTypeWord},
		{"application/octet-stream", "deck.pptx", FileTypePowerPoint},
		{"application/octet-stream", "note.odt", FileTypeODT},
		{"application/octet-stream", "report.hwpx", FileTypeHWP},
		{"application/zip", "sheet.xlsx", FileTypeExcel},
		{"application/zip", "doc.docx", FileTypeWord},
		{"application/zip", "deck.pptx", FileTypePowerPoint},
		{"application/zip", "note.odt", FileTypeODT},
		{"application/zip", "report.hwpx", FileTypeHWP},
		{"text/plain", "readme.txt", FileTypeText},
		{"application/octet-stream", "bin.dat", FileTypeUnspecified},
	}
	for _, tc := range cases {
		if got := ClassifyFileType(tc.mime, tc.name); got != tc.want {
			t.Fatalf("ClassifyFileType(%q, %q) = %d, want %d", tc.mime, tc.name, got, tc.want)
		}
	}
}
