package localapi

import (
	"bufio"
	"bytes"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"strings"
	"testing"

	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"github.com/sam/gemini-remote-linux/internal/robin"
)

func buildProcessQueryPartialGRPCFrame(convID, reqID, rcID, text string) []byte {
	f8 := proto.NewBuilder()
	f8.AppendString(1, "default_api:run_command")
	f8.AppendString(2, "Running command")

	tc := proto.NewBuilder()
	tc.AppendString(5, "Running command")
	tc.AppendMessage(8, f8.Bytes())
	tc.AppendString(10, "cid_stream_partial_1")

	remy := proto.NewBuilder()
	remy.AppendMessage(1, tc.Bytes())

	st := proto.NewBuilder()
	st.AppendMessage(13, remy.Bytes())

	dt := proto.NewBuilder()
	dt.AppendString(1, text)

	mr := proto.NewBuilder()
	mr.AppendString(1, rcID)
	mr.AppendMessage(2, dt.Bytes())
	mr.AppendInt32(19, proto.CompletenessPartial)

	ids := proto.NewBuilder()
	ids.AppendString(1, convID)
	ids.AppendString(2, reqID)

	cgr := proto.NewBuilder()
	cgr.AppendMessage(1, mr.Bytes())
	cgr.AppendMessage(2, ids.Bytes())
	cgr.AppendMessage(6, st.Bytes())

	stream := proto.NewBuilder()
	stream.AppendMessage(1, cgr.Bytes())

	const extClientGenerateRespStream uint32 = 1003
	respFrame := proto.NewBuilder()
	respFrame.AppendMessage(extClientGenerateRespStream, stream.Bytes())
	return robin.FrameGRPC(respFrame.Bytes())
}

func TestHandleChatStreamDoneResetsPolicyBlockedOnPartial(t *testing.T) {
	frame := buildProcessQueryPartialGRPCFrame("c_sse_partial", "r_sse_partial", "rc_p1", "still working")
	cli := newTestRobinClient(t, roundTripFunc(func(req *http.Request) (*http.Response, error) {
		hdr := make(http.Header)
		hdr.Set("Content-Type", "application/grpc")
		hdr.Set("Grpc-Status", "0")
		return &http.Response{
			StatusCode: http.StatusOK,
			Header:     hdr,
			Body:       io.NopCloser(bytes.NewReader(frame)),
		}, nil
	}), nil)

	srv := NewServer(&config.Config{DeviceID: "DEV-SSE-PARTIAL"}, cli, filepath.Join(t.TempDir(), "s.sock"))
	srv.SetRemoteController(&fakeRemoteController{
		ch: make(chan robin.ToolExecEvent, 1),
		annotateFn: func(convID string, acts []proto.RemoteToolActivity) {
			for i := range acts {
				acts[i].PolicyBlocked = true
			}
		},
	})

	req := httptest.NewRequest(http.MethodPost, "/v1/chat/stream", strings.NewReader(`{"text":"go"}`))
	rec := httptest.NewRecorder()
	srv.handleChatStream(rec, req)

	if rec.Code != http.StatusOK {
		t.Fatalf("expected 200, got=%d body=%s", rec.Code, rec.Body.String())
	}

	br := bufio.NewReader(rec.Body)
	var doneChunk *proto.ChatStreamChunk
	for {
		ev, err := readNextSSEEvent(br)
		if errors.Is(err, io.EOF) {
			break
		}
		if err != nil {
			t.Fatalf("SSE parse error: %v", err)
		}
		if ev.Event == "done" {
			var ch proto.ChatStreamChunk
			if err := json.Unmarshal([]byte(ev.Data), &ch); err != nil {
				t.Fatalf("JSON decode done chunk: %v", err)
			}
			doneChunk = &ch
		}
	}
	if doneChunk == nil {
		t.Fatalf("missing done SSE event")
	}
	if doneChunk.CompletenessState != proto.CompletenessPartial {
		t.Fatalf("expected CompletenessPartial, got=%d", doneChunk.CompletenessState)
	}
	if len(doneChunk.ToolActivities) == 0 {
		t.Fatalf("expected tool activities in done event")
	}
	for i, act := range doneChunk.ToolActivities {
		if act.PolicyBlocked {
			t.Fatalf("expected done ToolActivities[%d].PolicyBlocked=false on partial turn, got true", i)
		}
	}
}
