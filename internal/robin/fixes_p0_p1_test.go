package robin

import (
	"bytes"
	"compress/flate"
	"compress/gzip"
	"compress/zlib"
	"encoding/binary"
	"io"
	"strings"
	"testing"
	"time"

	"github.com/sam/gemini-remote-linux/internal/proto"
)

func TestReadLimitedBody(t *testing.T) {
	got, err := readLimitedBody(strings.NewReader("hello"), 10)
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if string(got) != "hello" {
		t.Fatalf("got %q, want %q", got, "hello")
	}

	got, err = readLimitedBody(strings.NewReader("0123456789ABCDEF"), 10)
	if err == nil {
		t.Fatal("expected truncation error when body exceeds limit")
	}
	if string(got) != "0123456789" {
		t.Fatalf("got %q, want truncated %q", got, "0123456789")
	}
}

func TestFormatToolOutput_PreservesErrMsgWithOutput(t *testing.T) {
	out := formatToolOutput(map[string]any{"output": "partial output"}, "exit status 1")
	if !strings.Contains(out, "partial output") || !strings.Contains(out, "Error: exit status 1") {
		t.Fatalf("expected both output and error, got %q", out)
	}

	out = formatToolOutput(map[string]any{"result": "some result"}, "timed out")
	if !strings.Contains(out, "some result") || !strings.Contains(out, "Error: timed out") {
		t.Fatalf("expected both result and error, got %q", out)
	}

	out = formatToolOutput(map[string]any{"content": map[string]any{"k": "v"}}, "permission denied")
	if !strings.Contains(out, `"k": "v"`) || !strings.Contains(out, "Error: permission denied") {
		t.Fatalf("expected both content JSON and error, got %q", out)
	}

	// Don't duplicate error message if already present in output.
	out = formatToolOutput(map[string]any{"output": "Error: boom"}, "boom")
	if strings.Count(out, "boom") != 1 {
		t.Fatalf("expected error not to be duplicated, got %q", out)
	}
}

func TestExtractToolError_IgnoresFalsyValues(t *testing.T) {
	cases := []struct {
		name string
		resp map[string]any
		want string
	}{
		{"empty map", map[string]any{}, ""},
		{"nil error", map[string]any{"error": nil}, ""},
		{"false error", map[string]any{"error": false}, ""},
		{"empty string", map[string]any{"error": ""}, ""},
		{"whitespace string", map[string]any{"error": "   "}, ""},
		{"true error", map[string]any{"error": true}, "true"},
		{"string error", map[string]any{"error": "disk full"}, "disk full"},
		{"numeric error", map[string]any{"error": 42}, "42"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := extractToolError(tc.resp); got != tc.want {
				t.Fatalf("extractToolError() = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestMergeToolActivities_PreservesFieldsAndNoEmptyIDCollision(t *testing.T) {
	// Empty ID activities must not collide.
	dst := []proto.RemoteToolActivity{
		{ID: "", Name: "run_command", Action: "exec", Command: "ls"},
	}
	incoming := []proto.RemoteToolActivity{
		{ID: "", Name: "run_command", Action: "exec", Command: "pwd"},
	}
	merged := mergeToolActivities(dst, incoming)
	if len(merged) != 2 {
		t.Fatalf("expected 2 distinct activities for empty IDs, got %d: %+v", len(merged), merged)
	}

	// Non-empty matching ID merges and preserves enriched fields.
	dst = []proto.RemoteToolActivity{
		{
			ID:            "call-1",
			Name:          "run_command",
			Action:        "exec",
			Summary:       "Running ls",
			Explanation:   "List files",
			Namespace:     "client",
			ToolName:      "run_command",
			PolicyBlocked: true,
			Command:       "ls -la",
			Output:        "file.txt",
			Detail:        "cwd=/tmp",
			DurationMs:    120,
			Failed:        true,
			ViewedImages:  []string{"/tmp/a.png"},
			SearchResults: []string{"hit1"},
		},
	}
	incoming = []proto.RemoteToolActivity{
		{
			ID:      "call-1",
			Summary: "Updated summary",
		},
	}
	merged = mergeToolActivities(dst, incoming)
	if len(merged) != 1 {
		t.Fatalf("expected 1 merged activity, got %d", len(merged))
	}
	got := merged[0]
	if got.Summary != "Updated summary" {
		t.Fatalf("expected incoming Summary to win, got %q", got.Summary)
	}
	if got.Name != "run_command" || got.Action != "exec" || got.Explanation != "List files" ||
		got.Namespace != "client" || got.ToolName != "run_command" || !got.PolicyBlocked ||
		got.Command != "ls -la" || got.Output != "file.txt" || got.Detail != "cwd=/tmp" ||
		got.DurationMs != 120 || !got.Failed ||
		len(got.ViewedImages) != 1 || got.ViewedImages[0] != "/tmp/a.png" ||
		len(got.SearchResults) != 1 || got.SearchResults[0] != "hit1" {
		t.Fatalf("enriched fields were lost during merge: %+v", got)
	}
}

func frameCompressed(payload []byte) []byte {
	var hdr [5]byte
	hdr[0] = 1
	binary.BigEndian.PutUint32(hdr[1:5], uint32(len(payload)))
	return append(hdr[:], payload...)
}

func TestReadGRPCFrame_DecompressionRouting(t *testing.T) {
	want := []byte("hello compressed grpc frame")

	// gzip
	var gzBuf bytes.Buffer
	gw := gzip.NewWriter(&gzBuf)
	_, _ = gw.Write(want)
	_ = gw.Close()
	got, err := ReadGRPCFrame(bytes.NewReader(frameCompressed(gzBuf.Bytes())))
	if err != nil || !bytes.Equal(got, want) {
		t.Fatalf("gzip frame: got=%q err=%v", got, err)
	}

	// corrupt gzip must fail immediately with gzip error (no fallback)
	corruptGZ := []byte{0x1f, 0x8b, 0x08, 0x00, 0xde, 0xad, 0xbe, 0xef}
	_, err = ReadGRPCFrame(bytes.NewReader(frameCompressed(corruptGZ)))
	if err == nil || !strings.Contains(err.Error(), "gzip") {
		t.Fatalf("expected gzip error for corrupt gzip frame, got %v", err)
	}

	// zlib
	var zlBuf bytes.Buffer
	zw := zlib.NewWriter(&zlBuf)
	_, _ = zw.Write(want)
	_ = zw.Close()
	got, err = ReadGRPCFrame(bytes.NewReader(frameCompressed(zlBuf.Bytes())))
	if err != nil || !bytes.Equal(got, want) {
		t.Fatalf("zlib frame: got=%q err=%v", got, err)
	}

	// raw flate
	var flBuf bytes.Buffer
	fw, _ := flate.NewWriter(&flBuf, flate.DefaultCompression)
	_, _ = fw.Write(want)
	_ = fw.Close()
	got, err = ReadGRPCFrame(bytes.NewReader(frameCompressed(flBuf.Bytes())))
	if err != nil || !bytes.Equal(got, want) {
		t.Fatalf("flate frame: got=%q err=%v", got, err)
	}
}

func TestDrainResponseUntilEOF_Over64KiB(t *testing.T) {
	// 128 KiB trailing data (> old 64 KiB cap) should still return true.
	body := io.NopCloser(bytes.NewReader(make([]byte, 128*1024)))
	if !drainResponseUntilEOF(body, time.Second, func() {}) {
		t.Fatal("expected gracefulEOF=true for 128 KiB trailing response")
	}

	// Data exceeding maxDrainEOFBytes should return false.
	tooBig := io.NopCloser(bytes.NewReader(make([]byte, maxDrainEOFBytes+16)))
	if drainResponseUntilEOF(tooBig, time.Second, func() {}) {
		t.Fatal("expected gracefulEOF=false when trailing data exceeds maxDrainEOFBytes")
	}
}
