package proto

import (
	"encoding/binary"
	"math"
	"testing"
)

func TestDecodeListGeminiNotebooksResponse(t *testing.T) {
	ts := NewBuilder()
	ts.AppendInt64(1, 1770000000)

	nb := NewBuilder()
	nb.AppendString(1, "notebooks/abc123")
	nb.AppendString(2, "System Design Notebook")
	nb.AppendMessage(3, ts.Bytes())
	nb.AppendInt32(4, 5)

	resp := NewBuilder()
	resp.AppendMessage(1, nb.Bytes())

	list, err := DecodeListGeminiNotebooksResponse(resp.Bytes())
	if err != nil {
		t.Fatalf("decode failed: %v", err)
	}
	if len(list) != 1 {
		t.Fatalf("expected 1 item, got %d", len(list))
	}
	if list[0].ID != "notebooks/abc123" || list[0].Title != "System Design Notebook" || list[0].SourceCount != 5 {
		t.Fatalf("unexpected decode result: %+v", list[0])
	}
}

func TestDecodeListRemySchedulesAndRecommended(t *testing.T) {
	hm := NewBuilder()
	hm.AppendInt32(1, 9)
	hm.AppendInt32(2, 30)

	daily := NewBuilder()
	daily.AppendMessage(1, hm.Bytes())

	sch := NewBuilder()
	sch.AppendString(1, "sch_remote_1")
	sch.AppendString(2, "Daily Morning Summary")
	sch.AppendInt32(3, 1)
	sch.AppendMessage(4, daily.Bytes())
	sch.AppendString(9, "UTC")
	sch.AppendString(10, "Summarize today's schedule")
	sch.AppendBool(12, true)
	sch.AppendString(13, "c_last_1")
	sch.AppendString(25, "Every day at 9:30 AM")

	resp := NewBuilder()
	resp.AppendMessage(1, sch.Bytes())

	list, err := DecodeListRemySchedulesResponse(resp.Bytes())
	if err != nil {
		t.Fatalf("schedule decode failed: %v", err)
	}
	if len(list) != 1 || list[0].TimeOfDay != "09:30" || list[0].ScheduleDesc != "Every day at 9:30 AM" || !list[0].Enabled {
		t.Fatalf("schedule decode mismatch: %+v", list)
	}

	tmpl := NewBuilder()
	tmpl.AppendString(1, "rec_1")
	tmpl.AppendString(2, "Weekly Tech Briefing")

	rec := NewBuilder()
	rec.AppendMessage(1, tmpl.Bytes())
	rec.AppendString(3, "Summarizes top news every Monday")
	rec.AppendString(4, "Summarize the latest tech news every Monday at 9 AM")

	recResp := NewBuilder()
	recResp.AppendMessage(1, rec.Bytes())

	recs, err := DecodeListRecommendedSchedulesResponse(recResp.Bytes())
	if err != nil || len(recs) != 1 || recs[0].Title != "Weekly Tech Briefing" {
		t.Fatalf("recommended schedule decode mismatch: %+v, err=%v", recs, err)
	}
}

func TestDecodeListGeminiAppArtifactsAndUsageInfo(t *testing.T) {
	ids := NewBuilder()
	ids.AppendString(1, "c_art_1")
	ids.AppendString(2, "r_art_1")
	ts := NewBuilder()
	ts.AppendInt64(1, 1770001234)
	payload := NewBuilder()
	payload.AppendString(1, "<html><body>Canvas preview</body></html>")

	art := NewBuilder()
	art.AppendMessage(1, ids.Bytes())
	art.AppendMessage(2, ts.Bytes())
	art.AppendInt32(3, 6)
	art.AppendString(4, "Dashboard Mockup")
	art.AppendMessage(5, payload.Bytes())
	art.AppendString(6, "rc_1")

	artResp := NewBuilder()
	artResp.AppendMessage(1, art.Bytes())

	arts, err := DecodeListGeminiAppArtifactsResponse(artResp.Bytes(), false)
	if err != nil || len(arts) != 1 || arts[0].Kind != "document" || arts[0].Title != "Dashboard Mockup" {
		t.Fatalf("artifact decode mismatch: %+v, err=%v", arts, err)
	}

	// UsageInfo test including float32 fixed32 field
	resetTs := NewBuilder()
	resetTs.AppendInt64(1, 1770099999)

	detail := NewBuilder()
	detail.AppendMessage(1, resetTs.Bytes())
	detail.AppendTag(2, WireFixed32)
	var f32 [4]byte
	binary.LittleEndian.PutUint32(f32[:], math.Float32bits(0.42))
	detail.buf = append(detail.buf, f32[:]...)
	detail.AppendString(3, "Current usage")

	bucket := NewBuilder()
	bucket.AppendInt32(1, 1)
	bucket.AppendMessage(2, detail.Bytes())

	notice := NewBuilder()
	notice.AppendString(1, "Usage limits reset periodically.")
	notice.AppendString(2, "https://support.google.com/gemini")

	uResp := NewBuilder()
	uResp.AppendMessage(3, bucket.Bytes())
	uResp.AppendMessage(4, notice.Bytes())

	info, err := DecodeGetUsageInfoResponse(uResp.Bytes())
	if err != nil || len(info.Buckets) != 1 {
		t.Fatalf("usage info decode failed: %+v, err=%v", info, err)
	}
	if info.Buckets[0].UsedRatio < 0.41 || info.Buckets[0].UsedRatio > 0.43 {
		t.Fatalf("usage ratio mismatch: %v", info.Buckets[0].UsedRatio)
	}
}

func TestDecodeGetUsageInfoResponseStableBucketOrder(t *testing.T) {
	makeBucket := func(bucketType int32, ratio float32) []byte {
		detail := NewBuilder()
		detail.AppendTag(2, WireFixed32)
		var f32 [4]byte
		binary.LittleEndian.PutUint32(f32[:], math.Float32bits(ratio))
		detail.buf = append(detail.buf, f32[:]...)

		b := NewBuilder()
		b.AppendInt32(1, bucketType)
		b.AppendMessage(2, detail.Bytes())
		return b.Bytes()
	}

	// Even if the server sends Weekly limit (2) before Current usage (1) due to protobuf map iteration order,
	// buckets must always be sorted as 1 (Current usage) -> 2 (Weekly limit) -> other.
	resp := NewBuilder()
	resp.AppendMessage(3, makeBucket(0, 0.90))
	resp.AppendMessage(3, makeBucket(2, 0.05))
	resp.AppendMessage(3, makeBucket(1, 0.02))

	info, err := DecodeGetUsageInfoResponse(resp.Bytes())
	if err != nil {
		t.Fatalf("usage info decode failed: %v", err)
	}
	if len(info.Buckets) != 3 {
		t.Fatalf("bucket count mismatch: got=%d want=3", len(info.Buckets))
	}
	wantTypes := []int32{1, 2, 0}
	wantLabels := []string{"Current usage", "Weekly limit", "Usage limit"}
	for i := range wantTypes {
		if info.Buckets[i].BucketType != wantTypes[i] || info.Buckets[i].Label != wantLabels[i] {
			t.Fatalf("buckets[%d] mismatch: got=(%d, %q) want=(%d, %q)",
				i, info.Buckets[i].BucketType, info.Buckets[i].Label, wantTypes[i], wantLabels[i])
		}
	}
}

func TestDecodeConversationTurnCleanTextAndStatus(t *testing.T) {
	disp := NewBuilder()
	disp.AppendString(1, "[span_0](start_span)original text[span_0](end_span)")

	mr := NewBuilder()
	mr.AppendString(1, "rc_clean")
	mr.AppendMessage(2, disp.Bytes())
	mr.AppendString(4, "Clean markdown text")

	toolMeta := NewBuilder()
	toolMeta.AppendString(3, "Google Search")
	toolMeta.AppendString(6, "Searching the web")
	toolWrap := NewBuilder()
	toolWrap.AppendString(1, "t1")
	toolWrap.AppendMessage(2, toolMeta.Bytes())
	status := NewBuilder()
	status.AppendMessage(2, toolWrap.Bytes())

	savedResp := NewBuilder()
	savedResp.AppendMessage(1, mr.Bytes())
	savedResp.AppendString(4, "rc_clean")
	savedResp.AppendMessage(5, status.Bytes())

	turn := NewBuilder()
	turn.AppendMessage(4, savedResp.Bytes())

	res := NewBuilder()
	res.AppendMessage(1, turn.Bytes())

	parsed, err := DecodeListConversationTurnsResponse(res.Bytes())
	if err != nil || len(parsed.Turns) != 1 {
		t.Fatalf("turn decode failed: %v", err)
	}
	got := parsed.Turns[0]
	if got.ModelText != "Clean markdown text" {
		t.Fatalf("clean text was not applied: %q", got.ModelText)
	}
	if len(got.ToolActivities) != 1 || got.ToolActivities[0].Name != "Google Search" {
		t.Fatalf("failed to parse history tool activities: %+v", got.ToolActivities)
	}
}

func TestCleanArtifactPreview(t *testing.T) {
	raw := "```html\n<!DOCTYPE html><html><head><title>Test Dashboard</title><style>body{color:red}</style></head><body><h1>Hello</h1><p>Preview body</p></body></html>\n```"
	got := cleanArtifactPreview(raw)
	if got != "HTML · Test Dashboard" {
		t.Fatalf("HTML title cleanup mismatch: %q", got)
	}
	noTitle := "```html\n<div><h1>Hello</h1><p>Preview body</p></div>\n```"
	got2 := cleanArtifactPreview(noTitle)
	if got2 == "" || got2[0] == '`' || got2[0] == '<' {
		t.Fatalf("HTML tag cleanup failed: %q", got2)
	}

	// Must handle Turkish capital dotted İ (U+0130, expands in byte length on strings.ToLower) without panicking.
	turkishTitle := "<!DOCTYPE html><html><!-- İİİİİİİİİ --><head><TITLE>İSTANBUL Report</TITLE></head><body>body</body></html>"
	if got3 := cleanArtifactPreview(turkishTitle); got3 != "HTML · İSTANBUL Report" {
		t.Fatalf("HTML title cleanup mismatch with Turkish İ: %q", got3)
	}
	turkishBody := "<html><!-- İİİİİİİİİ --><BODY><p>İSTANBUL body</p></BODY></html>"
	if got4 := cleanArtifactPreview(turkishBody); got4 != "İSTANBUL body" {
		t.Fatalf("HTML body cleanup mismatch with Turkish İ: %q", got4)
	}

	// <style>/<script> block tags and contents must both be stripped.
	withStyleScript := `<div><STYLE type="text/css">body { color: red; content: "<b>"; }</STYLE><p>Visible text</p><SCRIPT>const x = 1 < 2 && 3 > 1; alert("secret");</SCRIPT><span>end</span></div>`
	got5 := cleanArtifactPreview(withStyleScript)
	if got5 != "Visible text end" {
		t.Fatalf("failed to strip style/script content: got=%q", got5)
	}

	// Unclosed <style> blocks must not leak CSS content either.
	unclosedStyle := `<div>Visible sentence<style>.hidden { display: none; }`
	if got6 := cleanArtifactPreview(unclosedStyle); got6 != "Visible sentence" {
		t.Fatalf("failed to strip unclosed style block: got=%q", got6)
	}
}

func TestEncodeWriteFeedbackRequest(t *testing.T) {
	meta := EncodeChatRequestMetadata("ru-RU", "UTC", "dev-1")
	raw := EncodeWriteFeedbackRequest(meta, " c_123 ", " r_456 ", " rc_789 ", true, "  great answer  ")
	fields, err := ParseFields(raw)
	if err != nil {
		t.Fatalf("ParseFields failed: %v", err)
	}
	var (
		gotFeedback uint64
		gotComment  string
		gotIDs      []byte
		gotMeta     []byte
	)
	for _, f := range fields {
		switch f.Num {
		case 1:
			if f.WireType != WireVarint {
				t.Fatalf("field #1 (robin_feedback) wire type = %d, want varint", f.WireType)
			}
			gotFeedback = f.Varint
		case 2:
			if f.WireType != WireBytes {
				t.Fatalf("field #2 (comment) wire type = %d, want bytes", f.WireType)
			}
			gotComment = string(f.Bytes)
		case 5:
			if f.WireType != WireBytes {
				t.Fatalf("field #5 (request_identifiers) wire type = %d, want bytes", f.WireType)
			}
			gotIDs = f.Bytes
		case 8:
			if f.WireType != WireBytes {
				t.Fatalf("field #8 (metadata) wire type = %d, want bytes", f.WireType)
			}
			gotMeta = f.Bytes
		default:
			t.Fatalf("unexpected field #%d in WriteFeedbackRequest", f.Num)
		}
	}
	if gotFeedback != 1 {
		t.Fatalf("robin_feedback = %d, want 1 (positive)", gotFeedback)
	}
	if gotComment != "great answer" {
		t.Fatalf("comment = %q, want %q", gotComment, "great answer")
	}
	convID, reqID, respID := decodeRequestIdentifiers(gotIDs)
	if convID != "c_123" || reqID != "r_456" || respID != "rc_789" {
		t.Fatalf("request_identifiers = (%q, %q, %q), want (c_123, r_456, rc_789)", convID, reqID, respID)
	}
	if string(gotMeta) != string(meta) {
		t.Fatalf("metadata bytes mismatch")
	}

	// Negative feedback without comment should set field #1 = 2 and omit field #2.
	negRaw := EncodeWriteFeedbackRequest(nil, "c_1", "r_1", "rc_1", false, "   ")
	negFields, err := ParseFields(negRaw)
	if err != nil {
		t.Fatalf("ParseFields(neg) failed: %v", err)
	}
	var negFeedback uint64
	for _, f := range negFields {
		if f.Num == 1 {
			negFeedback = f.Varint
		}
		if f.Num == 2 {
			t.Fatalf("empty comment should be omitted")
		}
		if f.Num == 8 {
			t.Fatalf("empty metadata should be omitted")
		}
	}
	if negFeedback != 2 {
		t.Fatalf("negative robin_feedback = %d, want 2", negFeedback)
	}
}
