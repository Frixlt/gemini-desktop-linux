package proto

import (
	"encoding/hex"
	"strings"
	"testing"
)

func TestCollectUnknownFieldsAndFormat(t *testing.T) {
	b := NewBuilder()
	b.AppendInt32(1, 1)                                // known
	b.AppendMessage(extProcessQueryInitialResp, nil)   // known (1000)
	b.AppendString(1042, "future-extension-payload")   // unknown bytes
	b.AppendInt32(99, 7)                               // unknown varint
	b.AppendString(1042, "duplicate-ignored-for-list") // duplicate tag

	fields, err := ParseFields(b.Bytes())
	if err != nil {
		t.Fatalf("ParseFields failed: %v", err)
	}
	unk := CollectUnknownFields(fields, knownProcessQueryRespFields)
	if len(unk) != 2 {
		t.Fatalf("expected 2 unknown fields, got=%d (%+v)", len(unk), unk)
	}
	if unk[0].Num != 99 || unk[0].WireType != WireVarint {
		t.Fatalf("first unknown field mismatch: %+v", unk[0])
	}
	if unk[1].Num != 1042 || unk[1].WireType != WireBytes || unk[1].Size != len("future-extension-payload") {
		t.Fatalf("second unknown field mismatch: %+v", unk[1])
	}
	formatted := FormatUnknownFields(unk)
	if formatted != "#99(varint), #1042(bytes,24B)" {
		t.Fatalf("format mismatch: %q", formatted)
	}
}

// TestGoldenProcessQueryResponseWithFutureExtension verifies with a golden wire fixture
// that existing stream chunk parsing remains stable without regressions even when the
// server includes unknown future extension numbers.
func TestGoldenProcessQueryResponseWithFutureExtension(t *testing.T) {
	// Assemble golden wire payload:
	// - turn_sequence_number(1) = 1
	// - extContinuationIdentifiersRs(1014) -> { 1: "c_golden123", 2: "r_golden456" }
	// - extClientGenerateRespStream(1003) -> { 1: ClientGenerateResponse(text="hello", model="Gemini 3"), 2: end_of_data }
	// - unknown future extension 1099 -> "v2-meta"
	idInner := NewBuilder()
	idInner.AppendString(1, "c_golden123")
	idInner.AppendString(2, "r_golden456")
	idWrap := NewBuilder()
	idWrap.AppendMessage(1, idInner.Bytes())

	disp := NewBuilder()
	disp.AppendString(1, "hello")
	mr := NewBuilder()
	mr.AppendString(1, "rc_golden789")
	mr.AppendMessage(2, disp.Bytes())
	mr.AppendInt32(19, CompletenessComplete)

	genResp := NewBuilder()
	genResp.AppendMessage(1, mr.Bytes())
	genResp.AppendBool(9, true)
	genResp.AppendString(30, "Gemini 3")
	genResp.AppendString(77, "future-resp-field")

	streamMsg := NewBuilder()
	streamMsg.AppendMessage(1, genResp.Bytes())
	streamMsg.AppendMessage(2, nil)

	frame := NewBuilder()
	frame.AppendInt32(1, 1)
	frame.AppendMessage(extContinuationIdentifiersRs, idWrap.Bytes())
	frame.AppendMessage(extClientGenerateRespStream, streamMsg.Bytes())
	frame.AppendString(1099, "v2-meta")

	// Golden hex round-trip check (no private data)
	goldenHex := hex.EncodeToString(frame.Bytes())
	raw, err := hex.DecodeString(goldenHex)
	if err != nil {
		t.Fatalf("golden hex decode failed: %v", err)
	}

	chunks, err := DecodeProcessQueryResponseFrame(raw)
	if err != nil {
		t.Fatalf("DecodeProcessQueryResponseFrame failed: %v", err)
	}
	if len(chunks) < 3 {
		t.Fatalf("insufficient chunk count: %+v", chunks)
	}
	if chunks[0].ConversationID != "c_golden123" || chunks[0].RequestID != "r_golden456" {
		t.Fatalf("identifier chunk mismatch: %+v", chunks[0])
	}
	if chunks[1].Text != "hello" || chunks[1].ModelAttribution != "Gemini 3" || chunks[1].ResponseID != "rc_golden789" {
		t.Fatalf("body chunk mismatch: %+v", chunks[1])
	}
	if !chunks[2].TreeCompleted {
		t.Fatalf("missing end_of_data chunk: %+v", chunks[2])
	}

	// Verify unknown extension 1099 is detected accurately by CollectUnknownFields
	topFields, _ := ParseFields(raw)
	unk := CollectUnknownFields(topFields, knownProcessQueryRespFields)
	if len(unk) != 1 || unk[0].Num != 1099 {
		t.Fatalf("failed to detect unknown extension 1099: %+v", unk)
	}
	if !strings.Contains(FormatUnknownFields(unk), "#1099(bytes,7B)") {
		t.Fatalf("summary format error: %s", FormatUnknownFields(unk))
	}
}

func TestKnownClientGenerateRespFieldsIncludesProcessedFields(t *testing.T) {
	b := NewBuilder()
	b.AppendMessage(6, []byte{0x0a, 0x02, 'o', 'k'})  // status_update_response
	b.AppendString(25, "bard_mode_1")                 // bard_mode_id
	b.AppendMessage(34, []byte{0x12, 0x03, 'p', 'c', '1'}) // remote_device_target
	b.AppendString(88, "truly-unknown")

	fields, err := ParseFields(b.Bytes())
	if err != nil {
		t.Fatalf("ParseFields failed: %v", err)
	}
	unk := CollectUnknownFields(fields, knownClientGenerateRespFields)
	if len(unk) != 1 || unk[0].Num != 88 {
		t.Fatalf("fields 6, 25, and 34 should be treated as known: got=%+v", unk)
	}
}
