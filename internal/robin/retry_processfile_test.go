package robin

import (
	"bytes"
	"context"
	"errors"
	"io"
	"net/http"
	"sync/atomic"
	"testing"

	"github.com/sam/gemini-remote-linux/internal/auth"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
)

type retryRoundTripFunc func(*http.Request) (*http.Response, error)

func (f retryRoundTripFunc) RoundTrip(r *http.Request) (*http.Response, error) {
	return f(r)
}

func newTestClientWithRoundTrip(t *testing.T, rt http.RoundTripper) *Client {
	t.Helper()
	t.Setenv("XDG_CONFIG_HOME", t.TempDir())
	cfg := &config.Config{
		DeviceID:   "TEST-DEVICE-1",
		DeviceName: "test-host",
		Locale:     "ru-RU",
		TimeZone:   "UTC",
	}
	authMgr := auth.NewManager()
	if err := authMgr.ImportToken(context.Background(), "ya29.test-access-token"); err != nil {
		t.Fatalf("ImportToken failed: %v", err)
	}
	return &Client{
		cfg:             cfg,
		authMgr:         authMgr,
		h2Client:        &http.Client{Transport: rt},
		unaryRetryDelay: -1,
	}
}

func TestProcessFile_ServerStreamingDrainsToEOF(t *testing.T) {
	var calls atomic.Int32
	cli := newTestClientWithRoundTrip(t, retryRoundTripFunc(func(req *http.Request) (*http.Response, error) {
		calls.Add(1)
		if req.URL.Path != PathProcessFile {
			t.Fatalf("unexpected path: %s", req.URL.Path)
		}
		// Frame 1: IN_PROGRESS without cache_key
		f1 := proto.NewBuilder()
		f1.AppendInt32(2, proto.FileProcessingStatusInProgress)

		// Frame 2: SUCCESS with cache_key in processed_file_data
		pfd := proto.NewBuilder()
		pfd.AppendString(1, "cache-key-12345")
		f2 := proto.NewBuilder()
		f2.AppendInt32(2, proto.FileProcessingStatusSuccess)
		f2.AppendMessage(3, pfd.Bytes())

		var body bytes.Buffer
		body.Write(FrameGRPC(f1.Bytes()))
		body.Write(FrameGRPC(f2.Bytes()))

		hdr := make(http.Header)
		hdr.Set("Content-Type", "application/grpc")
		tr := make(http.Header)
		tr.Set("Grpc-Status", "0")
		return &http.Response{
			StatusCode: http.StatusOK,
			Header:     hdr,
			Trailer:    tr,
			Body:       io.NopCloser(bytes.NewReader(body.Bytes())),
		}, nil
	}))

	res, err := cli.ProcessFile(context.Background(), proto.ChatAttachment{
		BlobID:   "blob-abc",
		FileType: 1,
		MimeType: "image/png",
		Name:     "shot.png",
	})
	if err != nil {
		t.Fatalf("ProcessFile failed: %v", err)
	}
	if calls.Load() != 1 {
		t.Fatalf("expected 1 streaming call, got %d", calls.Load())
	}
	if res == nil || res.CacheKey != "cache-key-12345" || res.ProcessingStatus != proto.FileProcessingStatusSuccess {
		t.Fatalf("unexpected ProcessFileResult: %+v", res)
	}
}

func TestInvokeUnary_RetriesOnH2ConnectionLost(t *testing.T) {
	var calls atomic.Int32
	cli := newTestClientWithRoundTrip(t, retryRoundTripFunc(func(req *http.Request) (*http.Response, error) {
		n := calls.Add(1)
		if n == 1 {
			return nil, errors.New("http2: client connection lost")
		}
		payload := proto.NewBuilder()
		payload.AppendString(2, "next-page")
		hdr := make(http.Header)
		hdr.Set("Content-Type", "application/grpc")
		tr := make(http.Header)
		tr.Set("Grpc-Status", "0")
		return &http.Response{
			StatusCode: http.StatusOK,
			Header:     hdr,
			Trailer:    tr,
			Body:       io.NopCloser(bytes.NewReader(FrameGRPC(payload.Bytes()))),
		}, nil
	}))

	resp, err := cli.invokeUnary(context.Background(), PathListConversationTurns, []byte{0x08, 0x01})
	if err != nil {
		t.Fatalf("expected retry success, got error: %v", err)
	}
	if calls.Load() != 2 {
		t.Fatalf("expected 2 calls (1 failed + 1 retry), got %d", calls.Load())
	}
	if len(resp) == 0 {
		t.Fatal("expected non-empty response bytes")
	}
}
