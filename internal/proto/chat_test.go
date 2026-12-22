package proto

import (
	"strings"
	"testing"
	"time"
)

func TestEncodeProcessQueryFramesAndDecodeResponse(t *testing.T) {
	meta := EncodeChatRequestMetadata("en-US", "UTC", "test-device-id")
	f1, f2, f3 := EncodeProcessQueryFrames(meta, ChatQueryParams{
		Text:           "Hello",
		ConversationID: "c_123",
		Temporary:      true,
	})

	// Frame 1: turn_sequence_number(1)=1, verify 1001/1004/1010 are nested inside ProcessQueryInitialRequest(1000)
	p1, err := ParseFields(f1)
	if err != nil {
		t.Fatalf("failed to parse Frame 1: %v", err)
	}
	var initBytes []byte
	for _, f := range p1 {
		if f.Num == extProcessQueryInitialReq {
			initBytes = f.Bytes
		}
	}
	if len(initBytes) == 0 {
		t.Fatalf("Frame 1 missing ext 1000 (initial)")
	}
	initFields, err := ParseFields(initBytes)
	if err != nil {
		t.Fatalf("failed to parse InitialRequest: %v", err)
	}
	seen := map[uint32]bool{}
	for _, f := range initFields {
		seen[f.Num] = true
	}
	for _, reqExt := range []uint32{1, extClientGenerateFeature, extPrefetchInputFeature, extHalfCloseFeature} {
		if !seen[reqExt] {
			t.Fatalf("InitialRequest missing required field/extension %d", reqExt)
		}
	}

	// Frame 2: PrefetchInputRequest(1007).query(1) == "Hello"
	p2, err := ParseFields(f2)
	if err != nil {
		t.Fatalf("failed to parse Frame 2: %v", err)
	}
	var gotQuery string
	for _, f := range p2 {
		if f.Num == extPrefetchInputReq {
			sub, _ := ParseFields(f.Bytes)
			for _, sf := range sub {
				if sf.Num == 1 {
					gotQuery = string(sf.Bytes)
				}
			}
		}
	}
	if gotQuery != "Hello" {
		t.Fatalf("Frame 2 query mismatch: got=%q", gotQuery)
	}

	// Frame 3: PrefetchInputRequest(1007).commit(2) == Empty (WireBytes, len 0)
	p3, err := ParseFields(f3)
	if err != nil {
		t.Fatalf("failed to parse Frame 3: %v", err)
	}
	var commitFound bool
	for _, f := range p3 {
		if f.Num == extPrefetchInputReq {
			sub, _ := ParseFields(f.Bytes)
			for _, sf := range sub {
				if sf.Num == 2 && sf.WireType == WireBytes && len(sf.Bytes) == 0 {
					commitFound = true
				}
			}
		}
	}
	if !commitFound {
		t.Fatalf("Frame 3 missing Empty commit (field 2, WireBytes)")
	}

	// Verify ProcessQueryResponse decoding
	dt := NewBuilder()
	dt.AppendString(1, "Nice to meet you!")
	thDt := NewBuilder()
	thDt.AppendString(1, "Drafting greeting")
	th := NewBuilder()
	th.AppendMessage(1, thDt.Bytes())
	mr := NewBuilder()
	mr.AppendString(1, "rc_1")
	mr.AppendMessage(2, dt.Bytes())
	mr.AppendMessage(12, th.Bytes())
	mr.AppendInt32(19, CompletenessComplete)

	ids := NewBuilder()
	ids.AppendString(1, "c_abc")
	ids.AppendString(2, "r_xyz")

	tu := NewBuilder()
	tu.AppendString(1, "Greeting Chat")

	cgr := NewBuilder()
	cgr.AppendMessage(1, mr.Bytes())
	cgr.AppendMessage(2, ids.Bytes())
	cgr.AppendMessage(4, tu.Bytes())
	cgr.AppendBool(9, true)
	cgr.AppendString(30, "Gemini 3")

	stream := NewBuilder()
	stream.AppendMessage(1, cgr.Bytes())

	respFrame := NewBuilder()
	respFrame.AppendMessage(extClientGenerateRespStream, stream.Bytes())

	chunks, err := DecodeProcessQueryResponseFrame(respFrame.Bytes())
	if err != nil || len(chunks) != 1 {
		t.Fatalf("response decode failed: chunks=%d err=%v", len(chunks), err)
	}
	c := chunks[0]
	if c.ConversationID != "c_abc" || c.RequestID != "r_xyz" || c.ResponseID != "rc_1" ||
		c.Text != "Nice to meet you!" || c.Thoughts != "Drafting greeting" || c.Title != "Greeting Chat" || !c.TreeCompleted {
		t.Fatalf("unexpected decode result: %+v", c)
	}
}

func TestDecodeConversationTurnRichFields(t *testing.T) {
	// User-attached image (SavedUserQuery.f5.f4)
	dim := NewBuilder()
	dim.AppendInt32(1, 485)
	dim.AppendInt32(2, 1000)

	attItem := NewBuilder()
	attItem.AppendString(3, "sample.jpg")
	attItem.AppendString(4, "https://lh3.googleusercontent.com/gg/sample")
	attItem.AppendString(12, "image/jpeg")
	attItem.AppendMessage(16, dim.Bytes())

	attList := NewBuilder()
	attList.AppendMessage(4, attItem.Bytes())

	uq := NewBuilder()
	uq.AppendString(1, "Edit this image")
	uq.AppendMessage(5, attList.Bytes())

	savedReq := NewBuilder()
	savedReq.AppendMessage(1, uq.Bytes())

	// Canvas artifact (ModelResponse.f13)
	artMeta := NewBuilder()
	artMeta.AppendString(1, "c_1_demo.tsx")
	artMeta.AppendString(13, "react")

	artCode := NewBuilder()
	artCode.AppendString(1, "export default function App() { return null; }")
	artCode.AppendString(2, "react")

	artF1 := NewBuilder()
	artF1.AppendMessage(5, artCode.Bytes())
	artF3 := NewBuilder()
	artF3.AppendMessage(1, artF1.Bytes())

	art := NewBuilder()
	art.AppendMessage(1, artMeta.Bytes())
	art.AppendMessage(3, artF3.Bytes())
	art.AppendString(6, "Demo Canvas App")
	art.AppendString(7, "https://gemini.google.com/app/1?canvas-id=demo")

	mr := NewBuilder()
	mr.AppendString(1, "rc_10")
	mr.AppendString(4, "Here is the result.\nhttp://googleusercontent.com/immersive_entry_chip/0")
	mr.AppendMessage(13, art.Bytes())

	// Scheduled task title (StatusUpdateResponse.f13.f9)
	remy := NewBuilder()
	remy.AppendString(9, "Daily Briefing")
	st := NewBuilder()
	st.AppendMessage(13, remy.Bytes())

	savedResp := NewBuilder()
	savedResp.AppendMessage(1, mr.Bytes())
	savedResp.AppendString(4, "rc_10")
	savedResp.AppendMessage(5, st.Bytes())
	savedResp.AppendBool(11, true) // aborted

	ids := NewBuilder()
	ids.AppendString(1, "c_1")
	ids.AppendString(2, "r_1")

	schedFlag := NewBuilder()
	schedFlag.AppendInt32(1, 1)

	turn := NewBuilder()
	turn.AppendMessage(1, ids.Bytes())
	turn.AppendMessage(3, savedReq.Bytes())
	turn.AppendMessage(4, savedResp.Bytes())
	turn.AppendMessage(17, schedFlag.Bytes())

	resp := NewBuilder()
	resp.AppendMessage(1, turn.Bytes())

	decoded, err := DecodeListConversationTurnsResponse(resp.Bytes())
	if err != nil || len(decoded.Turns) != 1 {
		t.Fatalf("turn decode failed: turns=%d err=%v", len(decoded.Turns), err)
	}
	got := decoded.Turns[0]
	if len(got.UserAttachments) != 1 || got.UserAttachments[0].Name != "sample.jpg" ||
		got.UserAttachments[0].Width != 485 || got.UserAttachments[0].Height != 1000 {
		t.Fatalf("user attachment decode mismatch: %+v", got.UserAttachments)
	}
	if len(got.Artifacts) != 1 || got.Artifacts[0].Title != "Demo Canvas App" ||
		got.Artifacts[0].Language != "react" || got.Artifacts[0].Content == "" ||
		got.Artifacts[0].URL == "" {
		t.Fatalf("Canvas artifact decode mismatch: %+v", got.Artifacts)
	}
	if !got.IsScheduledRun || got.ScheduledTitle != "Daily Briefing" || !got.Aborted {
		t.Fatalf("schedule/aborted metadata mismatch: sched=%v title=%q aborted=%v", got.IsScheduledRun, got.ScheduledTitle, got.Aborted)
	}
}

func TestCleanToolStatusTextAndDedup(t *testing.T) {
	got := cleanToolStatusText("{tool_logo_placeholder} Connecting to {tool_name_placeholder}", "YouTube")
	if got != "Connecting to YouTube" {
		t.Fatalf("placeholder cleanup failed: %q", got)
	}

	deduped := dedupToolActivities([]RemoteToolActivity{
		{Name: "YouTube", Action: "Connecting to YouTube"},
		{Name: "YouTube", Action: "Connecting to YouTube"},
		{Name: "Google Search", Action: "Searching"},
	})
	if len(deduped) != 2 {
		t.Fatalf("failed to deduplicate tool activities: %+v", deduped)
	}
}

func TestEncodeAndDecodeDriveAttachment(t *testing.T) {
	f1, f2, f3 := EncodeProcessQueryFrames(nil, ChatQueryParams{
		Text: "Analyze Drive file",
		Attachments: []ChatAttachment{
			{
				Name:            "report.pdf",
				MimeType:        "application/pdf",
				DriveResourceID: "1abcDEF_drive_id",
			},
		},
	})
	if len(f1) == 0 || len(f2) == 0 || len(f3) == 0 {
		t.Fatal("frame encoding failed")
	}

	// Verify SavedUserAttachments (field 5: DriveFile) decoding
	df := NewBuilder()
	df.AppendString(1, "1abcDEF_drive_id")
	df.AppendString(2, "report.pdf")
	df.AppendString(3, "application/pdf")

	att := NewBuilder()
	att.AppendMessage(5, df.Bytes())

	decoded := decodeSavedUserAttachments(att.Bytes())
	if len(decoded) != 1 {
		t.Fatalf("Drive attachment count mismatch: %+v", decoded)
	}
	wantURL := "https://drive.google.com/file/d/1abcDEF_drive_id/view"
	if decoded[0].URL != wantURL || decoded[0].Name != "report.pdf" || decoded[0].MimeType != "application/pdf" {
		t.Fatalf("Drive attachment value mismatch: %+v", decoded[0])
	}
}

func TestDecodeModelResponseExtractsFollowUpAndElicitations(t *testing.T) {
	displayRaw := "Today in Paju it is clear and crisp.\n\n" +
		`<FollowUp label="Would you like an outfit guide?" query="Put together an outfit guide for Paju weather."/>` + "\n\n" +
		`<ElicitationsGroup message="More topics to explore:">` + "\n" +
		`  <Elicitation label="Outfit chart by temperature" query="Create a recommended outfit chart by temperature."/>` + "\n" +
		`  <Elicitation label="Average November climate" query="Tell me about Paju's average November climate."/>` + "\n" +
		`</ElicitationsGroup>`
	cleanRaw := "Today in Paju it is clear and crisp.\n\nWould you like an outfit guide?\n\nMore topics to explore:\nOutfit chart by temperature\nAverage November climate"

	dt := NewBuilder()
	dt.AppendString(1, displayRaw)
	mr := NewBuilder()
	mr.AppendString(1, "rc_weather")
	mr.AppendMessage(2, dt.Bytes())
	mr.AppendString(4, cleanRaw)

	got := decodeModelResponse(mr.Bytes())
	if got.Text != "Today in Paju it is clear and crisp." {
		t.Fatalf("body text mismatch after stripping follow-up tags: %q", got.Text)
	}
	if got.FollowUp == nil || got.FollowUp.Label != "Would you like an outfit guide?" ||
		got.FollowUp.Query != "Put together an outfit guide for Paju weather." {
		t.Fatalf("FollowUp parse mismatch: %+v", got.FollowUp)
	}
	if got.Elicitations == nil || got.Elicitations.Message != "More topics to explore:" ||
		len(got.Elicitations.Items) != 2 || got.Elicitations.Items[1].Label != "Average November climate" {
		t.Fatalf("ElicitationsGroup parse mismatch: %+v", got.Elicitations)
	}

	// Incomplete trailing tags during streaming must not be exposed as raw XML.
	partial := "Here is the answer.\n\n<ElicitationsGroup message=\"More topics\">\n  <Elicitation label=\"Item"
	cleaned, fu, el, had := extractInteractiveSuggestions(partial)
	if !had || fu != nil || el != nil || cleaned != "Here is the answer." {
		t.Fatalf("failed to mask incomplete streaming tag: cleaned=%q fu=%+v el=%+v had=%v", cleaned, fu, el, had)
	}
}

func TestDecodeModelResponsePreservesLiteralTagsInCodeAndProse(t *testing.T) {
	body := "- `internal/proto/chat.go`: strips `<FollowUp>` and `<ElicitationsGroup>` tags from response bodies.\n\n" +
		"```xml\n<ElicitationsGroup message=\"Example\">\n  <Elicitation label=\"A\" query=\"A\"/>\n</ElicitationsGroup>\n```\n\n" +
		"Mentions of <ElicitationsGroup> in prose should also remain intact."

	dt := NewBuilder()
	dt.AppendString(1, body)
	mr := NewBuilder()
	mr.AppendString(1, "rc_literal")
	mr.AppendMessage(2, dt.Bytes())
	mr.AppendString(4, body)
	mr.AppendInt32(19, CompletenessComplete)

	got := decodeModelResponse(mr.Bytes())
	if got.Text != body {
		t.Fatalf("literal tags in code/prose were truncated:\ngot =%q\nwant=%q", got.Text, body)
	}
	if got.FollowUp != nil || got.Elicitations != nil {
		t.Fatalf("example tags in code were mistaken for real suggestions: followUp=%+v elicitations=%+v", got.FollowUp, got.Elicitations)
	}

	// During partial streaming chunks (CompletenessPartial), text after inline backtick code must not be truncated.
	mrPartial := NewBuilder()
	mrPartial.AppendString(1, "rc_partial_literal")
	mrPartial.AppendMessage(2, dt.Bytes())
	mrPartial.AppendInt32(19, CompletenessPartial)
	gotPartial := decodeModelResponse(mrPartial.Bytes())
	if gotPartial.Text != body {
		t.Fatalf("literal tags in code/prose were truncated during partial streaming:\ngot =%q\nwant=%q", gotPartial.Text, body)
	}
}

func TestMarkdownCodeRangesLinearOnUnclosedBackticks(t *testing.T) {
	// 1) Pathological input with repeated unclosed increasing-length backtick runs (previously O(N^2))
	var b strings.Builder
	for k := 1; k <= 350; k++ {
		b.WriteString(strings.Repeat("`", k))
		b.WriteString(" x ")
	}
	pathological := b.String()

	start := time.Now()
	ranges := markdownCodeRanges(pathological)
	elapsed := time.Since(start)
	if len(ranges) != 0 {
		t.Fatalf("expected no code ranges for unmatched increasing backtick runs: got=%d", len(ranges))
	}
	if elapsed > 500*time.Millisecond {
		t.Fatalf("markdownCodeRanges did not complete in linear time: elapsed=%v", elapsed)
	}

	// 2) Mixed input accuracy check: unclosed backticks + valid inline code + fenced code block
	mixed := strings.Repeat("` ", 1000) + "``valid `code` span`` trailing `\n```go\nfmt.Println(`hi`)\n```\nend"
	mixedRanges := markdownCodeRanges(mixed)
	if len(mixedRanges) != 2 {
		// The first 1000 single backticks form 500 pairs + 1 ``valid...`` span + 1 fenced block = 502 ranges
		if len(mixedRanges) != 502 {
			t.Fatalf("mixed input code range count mismatch: got=%d", len(mixedRanges))
		}
	}
	if got := mixed[mixedRanges[500][0]:mixedRanges[500][1]]; got != "``valid `code` span``" {
		t.Fatalf("inline code span extraction mismatch: got=%q", got)
	}
	if got := mixed[mixedRanges[501][0]:mixedRanges[501][1]]; got != "```go\nfmt.Println(`hi`)\n```\n" {
		t.Fatalf("fenced code block extraction mismatch: got=%q", got)
	}

	// 3) Must still handle an odd trailing unclosed single backtick properly
	unclosedOnly := "prefix " + strings.Repeat("`` a ", 500) + "` unmatched"
	unclosedRanges := markdownCodeRanges(unclosedOnly)
	if len(unclosedRanges) != 250 {
		t.Fatalf("expected 250 closed double-backtick pairs, got=%d", len(unclosedRanges))
	}
}

func TestExtractInteractiveSuggestionsReusesShiftedCodeRanges(t *testing.T) {
	// Even after earlier <FollowUp> removal shifts byte offsets significantly,
	// <ElicitationsGroup> and incomplete tags inside code blocks must be preserved,
	// while real <ElicitationsGroup> and trailing incomplete tags outside code are stripped.
	raw := "Start of body\n\n" +
		`<FollowUp label="First suggestion" query="First query"/>` + "\n\n" +
		"Example code: `<ElicitationsGroup message=\"inline\"><Elicitation label=\"X\" query=\"X\"/></ElicitationsGroup>`\n\n" +
		`<ElicitationsGroup message="Real group">` + "\n" +
		`  <Elicitation label="Item 1" query="Query 1"/>` + "\n" +
		`</ElicitationsGroup>` + "\n\n" +
		"```xml\n<Elicitation label=\"incomplete-in-code\n```\n\n" +
		"<Elicitation label=\"real-incomplete-tail"

	cleaned, fu, el, had := extractInteractiveSuggestionsWithMode(raw, true)
	if !had {
		t.Fatal("expected had=true for extracted follow-up tags")
	}
	if fu == nil || fu.Label != "First suggestion" || fu.Query != "First query" {
		t.Fatalf("FollowUp extraction mismatch: %+v", fu)
	}
	if el == nil || el.Message != "Real group" || len(el.Items) != 1 || el.Items[0].Label != "Item 1" {
		t.Fatalf("ElicitationsGroup extraction mismatch: %+v", el)
	}
	if !strings.Contains(cleaned, "`<ElicitationsGroup message=\"inline\"><Elicitation label=\"X\" query=\"X\"/></ElicitationsGroup>`") {
		t.Fatalf("example tag inside inline code was corrupted: %q", cleaned)
	}
	if !strings.Contains(cleaned, "```xml\n<Elicitation label=\"incomplete-in-code\n```") {
		t.Fatalf("incomplete tag inside fenced code block was corrupted: %q", cleaned)
	}
	if strings.Contains(cleaned, "real-incomplete-tail") {
		t.Fatalf("incomplete tail outside code was not stripped: %q", cleaned)
	}
}
