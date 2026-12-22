package proto

import (
	"encoding/json"
	"strings"
	"testing"
)

func TestDecodeRemyToolCallF8NamespaceAndToolName(t *testing.T) {
	// 1) PC remote tool: f8(1: "client", 2: "write_to_file")
	f8Client := NewBuilder()
	f8Client.AppendString(1, "client")
	f8Client.AppendString(2, "write_to_file")

	tcClient := NewBuilder()
	tcClient.AppendString(1, "Edit main.go")
	tcClient.AppendString(5, "Write file")
	tcClient.AppendMessage(8, f8Client.Bytes())
	tcClient.AppendString(10, "call_client_1")

	// 2) Server tool: f8(1: "google", 2: "search")
	f8Server := NewBuilder()
	f8Server.AppendString(1, "google")
	f8Server.AppendString(2, "search")

	tcServer := NewBuilder()
	tcServer.AppendString(2, "Web search")
	tcServer.AppendString(5, "Google Search")
	tcServer.AppendMessage(8, f8Server.Bytes())
	tcServer.AppendString(10, "call_server_1")

	remy := NewBuilder()
	remy.AppendMessage(1, tcClient.Bytes())
	remy.AppendMessage(1, tcServer.Bytes())

	status := NewBuilder()
	status.AppendMessage(13, remy.Bytes())

	_, _, acts := decodeStatusUpdateResponseDetail(status.Bytes())
	if len(acts) != 2 {
		t.Fatalf("expected 2 tool activities, got=%d (%+v)", len(acts), acts)
	}
	if acts[0].ID != "call_client_1" || acts[0].Namespace != "client" || acts[0].ToolName != "write_to_file" || !acts[0].IsClientTool() {
		t.Fatalf("client tool f8 decode mismatch: %+v", acts[0])
	}
	if acts[1].ID != "call_server_1" || acts[1].Namespace != "google" || acts[1].ToolName != "search" || acts[1].IsClientTool() {
		t.Fatalf("server tool f8 decode mismatch: %+v", acts[1])
	}

	// JSON backwards compatibility check: false/empty fields must be omitted via omitempty.
	rawJSON, err := json.Marshal(RemoteToolActivity{ID: "x", Name: "view_file"})
	if err != nil {
		t.Fatalf("JSON marshal failed: %v", err)
	}
	s := string(rawJSON)
	if strings.Contains(s, "policy_blocked") || strings.Contains(s, "namespace") || strings.Contains(s, "tool_name") {
		t.Fatalf("empty fields should be omitted via omitempty: %s", s)
	}
}

func TestDecodeConversationAgentAndStateFields(t *testing.T) {
	regular := NewBuilder()
	regular.AppendString(1, "c_regular")
	regular.AppendString(2, "General Chat")
	regular.AppendInt32(19, ClientConversationStateIdle)
	regular.AppendInt32(22, ClientConversationTypeDefault)

	subagent := NewBuilder()
	subagent.AppendString(1, "c_subagent")
	subagent.AppendString(2, "Subagent Task")
	subagent.AppendBool(15, true)
	subagent.AppendInt32(19, ClientConversationStateRunning)
	subagent.AppendInt32(22, ClientConversationTypeAgent)

	goal := NewBuilder()
	goal.AppendString(1, "c_goal")
	goal.AppendString(2, "Agent Goal")
	goal.AppendInt32(19, ClientConversationStateWaitingForUser)
	goal.AppendInt32(22, ClientConversationTypeAgentGoal)

	resp := NewBuilder()
	resp.AppendMessage(1, regular.Bytes())
	resp.AppendMessage(1, subagent.Bytes())
	resp.AppendMessage(1, goal.Bytes())

	decoded, err := DecodeListConversationsResponse(resp.Bytes())
	if err != nil {
		t.Fatalf("DecodeListConversationsResponse failed: %v", err)
	}
	if len(decoded.Conversations) != 3 {
		t.Fatalf("expected 3 conversations, got=%d", len(decoded.Conversations))
	}
	if decoded.Conversations[0].IsAgentConversation() || decoded.Conversations[0].InProgress {
		t.Fatalf("regular chat was misclassified as an agent conversation: %+v", decoded.Conversations[0])
	}
	if !decoded.Conversations[1].IsAgentConversation() || !decoded.Conversations[1].InProgress || decoded.Conversations[1].ConversationState != ClientConversationStateRunning {
		t.Fatalf("running subagent decode mismatch: %+v", decoded.Conversations[1])
	}
	if !decoded.Conversations[2].IsAgentConversation() || decoded.Conversations[2].ConversationState != ClientConversationStateWaitingForUser {
		t.Fatalf("waiting agent goal decode mismatch: %+v", decoded.Conversations[2])
	}
}

func TestDecodeModelResponse_ActionCardConfirmation(t *testing.T) {
	detail := NewBuilder()
	detail.AppendString(1, "Details")
	detail.AppendString(2, `{"temporary":true,"wait_seconds":15,"prompt":"test"}`)

	btnCancel := NewBuilder()
	btnCancel.AppendString(1, "Cancel")
	btnAllow := NewBuilder()
	btnAllow.AppendString(1, "Allow")

	card := NewBuilder()
	card.AppendString(1, "Run gemini_remote_run?")
	card.AppendString(2, "Allow Gemini to run gemini_remote_run on your machine?")
	card.AppendMessage(3, detail.Bytes())
	card.AppendMessage(4, btnCancel.Bytes())
	card.AppendMessage(4, btnAllow.Bytes())

	block := NewBuilder()
	block.AppendMessage(42, card.Bytes())

	tree := NewBuilder()
	tree.AppendMessage(1, block.Bytes())

	placeholder := "http" + "://example.invalid/action_card_content/12473211871870736384"
	mr := NewBuilder()
	mr.AppendString(1, "rc_action_card_1")
	mr.AppendString(4, placeholder)
	mr.AppendMessage(5, tree.Bytes())

	decoded := decodeModelResponse(mr.Bytes())
	if decoded.Text != "" {
		t.Fatalf("expected action_card_content placeholder to be stripped, got %q", decoded.Text)
	}
	if decoded.ConfirmationRequest == nil {
		t.Fatal("expected ConfirmationRequest to be decoded")
	}
	c := decoded.ConfirmationRequest
	if c.Title != "Run gemini_remote_run?" {
		t.Fatalf("unexpected title: %q", c.Title)
	}
	if c.Description != "Allow Gemini to run gemini_remote_run on your machine?" {
		t.Fatalf("unexpected description: %q", c.Description)
	}
	if c.Command != `{"temporary":true,"wait_seconds":15,"prompt":"test"}` {
		t.Fatalf("unexpected command: %q", c.Command)
	}
	if c.ApproveText != "Allow" || c.DenyText != "Cancel" {
		t.Fatalf("unexpected buttons: approve=%q deny=%q", c.ApproveText, c.DenyText)
	}
}

func TestEncodeProcessQueryFrames_FileRawContents(t *testing.T) {
	meta := EncodeChatRequestMetadata("ru-RU", "UTC", "DEV-1")
	raw := []byte{0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a}
	f1, _, _ := EncodeProcessQueryFrames(meta, ChatQueryParams{
		Text: "describe",
		Attachments: []ChatAttachment{
			{
				Name:       "shot.png",
				MimeType:   "image/png",
				FileSource: FileSourceUserUploaded, // should be normalized to FileSourceScreenContext (9)
				RawData:    raw,
			},
		},
	})

	// Walk f1 -> ext 1000 (initReq) -> ext 1001 (genFeat) -> field 1 (genReq) -> field 1 (uq) -> field 3 (uqa)
	findBytes := func(data []byte, fieldNum uint32) []byte {
		fields, err := ParseFields(data)
		if err != nil {
			t.Fatalf("ParseFields failed: %v", err)
		}
		for _, f := range fields {
			if f.Num == fieldNum && f.WireType == WireBytes {
				return f.Bytes
			}
		}
		return nil
	}

	initReq := findBytes(f1, extProcessQueryInitialReq)
	genFeat := findBytes(initReq, extClientGenerateFeature)
	genReq := findBytes(genFeat, 1)
	uq := findBytes(genReq, 1)
	uqa := findBytes(uq, 3)
	if len(uqa) == 0 {
		t.Fatal("expected UserQueryAttachment in field 3")
	}
	if blob := findBytes(uqa, 1); len(blob) != 0 {
		t.Fatalf("expected no Blob (field 1) when RawData is set, got %d bytes", len(blob))
	}
	if gotName := string(findBytes(uqa, 2)); gotName != "shot.png" {
		t.Fatalf("expected attachment name shot.png, got %q", gotName)
	}
	frc := findBytes(uqa, 11)
	if len(frc) == 0 {
		t.Fatal("expected file_raw_contents in field 11")
	}
	frcFields, err := ParseFields(frc)
	if err != nil {
		t.Fatalf("ParseFields(frc) failed: %v", err)
	}
	var gotBytes []byte
	var gotMime string
	var gotSrc int32
	for _, f := range frcFields {
		switch f.Num {
		case 1:
			gotBytes = f.Bytes
		case 2:
			gotMime = string(f.Bytes)
		case 3:
			gotSrc = int32(f.Varint)
		}
	}
	if string(gotBytes) != string(raw) {
		t.Fatalf("unexpected raw bytes: %x", gotBytes)
	}
	if gotMime != "image/png" {
		t.Fatalf("unexpected mime: %q", gotMime)
	}
	if gotSrc != FileSourceScreenContext {
		t.Fatalf("expected file_source=%d, got %d", FileSourceScreenContext, gotSrc)
	}
}

func TestDedupToolActivitiesLosslessMerge(t *testing.T) {
	in := []RemoteToolActivity{
		{
			ID:       "c1",
			Name:     "Running MCP tool",
			ToolName: "execute_mcp",
			Command:  `{"server":"git","tool":"git_status"}`,
		},
		{
			ID:            "c1",
			Name:          "Running MCP tool",
			Namespace:     "client",
			Output:        `{"clean":true}`,
			Detail:        "git/git_status",
			DurationMs:    150,
			Failed:        true,
			ViewedImages:  []string{"/tmp/a.png"},
			SearchResults: []string{"https://example.com"},
			PolicyBlocked: true,
		},
	}
	out := dedupToolActivities(in)
	if len(out) != 1 {
		t.Fatalf("expected 1 merged activity, got %d", len(out))
	}
	got := out[0]
	if got.Namespace != "client" || got.ToolName != "execute_mcp" || got.Command == "" ||
		got.Output != `{"clean":true}` || got.Detail != "git/git_status" ||
		got.DurationMs != 150 || !got.Failed || got.PolicyBlocked ||
		len(got.ViewedImages) != 1 || len(got.SearchResults) != 1 {
		t.Fatalf("dedupToolActivities dropped fields during merge: %+v", got)
	}
}

func TestDecodeStatusUpdateRetainsSparseRemyToolCalls(t *testing.T) {
	f8 := NewBuilder()
	f8.AppendString(1, "client")
	f8.AppendString(2, "gemini_remote_run")

	tcIDOnly := NewBuilder()
	tcIDOnly.AppendString(10, "call_id_only")

	tcToolOnly := NewBuilder()
	tcToolOnly.AppendMessage(8, f8.Bytes())

	tcExplOnly := NewBuilder()
	tcExplOnly.AppendString(1, "Spawning subagent")

	remy := NewBuilder()
	remy.AppendMessage(1, tcIDOnly.Bytes())
	remy.AppendMessage(1, tcToolOnly.Bytes())
	remy.AppendMessage(1, tcExplOnly.Bytes())

	st := NewBuilder()
	st.AppendMessage(13, remy.Bytes())

	_, _, acts := decodeStatusUpdateResponseDetail(st.Bytes())
	if len(acts) != 3 {
		t.Fatalf("expected all 3 sparse RemyToolCall items retained, got %d: %+v", len(acts), acts)
	}
	if acts[0].ID != "call_id_only" {
		t.Fatalf("unexpected first item: %+v", acts[0])
	}
	if acts[1].ToolName != "gemini_remote_run" || acts[1].Namespace != "client" {
		t.Fatalf("unexpected second item: %+v", acts[1])
	}
	if acts[2].Explanation != "Spawning subagent" {
		t.Fatalf("unexpected third item: %+v", acts[2])
	}
}

func TestHighlightToAskContextEncodeDecode(t *testing.T) {
	// 1) Encode HighlightToAskContext (#68) inside GenerateRequest (frame1 -> extProcessQueryInitialReq -> extClientGenerateFeature -> #1).
	meta := EncodeChatRequestMetadata("ru-RU", "UTC", "dev-1")
	frame1, _, _ := EncodeProcessQueryFrames(meta, ChatQueryParams{
		Text:            "дай пример",
		QuotedText:      "Линейное преобразование дисперсии",
		ConversationID:  "c_abc",
		ParentRequestID: "r_123",
	})
	f1Fields, err := ParseFields(frame1)
	if err != nil {
		t.Fatalf("ParseFields(frame1) failed: %v", err)
	}
	var gotQuoted, gotReqID, gotConvID string
	for _, f := range f1Fields {
		if f.Num != extProcessQueryInitialReq || f.WireType != WireBytes {
			continue
		}
		initFields, _ := ParseFields(f.Bytes)
		for _, inf := range initFields {
			if inf.Num != extClientGenerateFeature || inf.WireType != WireBytes {
				continue
			}
			gf, _ := ParseFields(inf.Bytes)
			for _, g := range gf {
				if g.Num != 1 || g.WireType != WireBytes {
					continue
				}
				reqFields, _ := ParseFields(g.Bytes)
				for _, rf := range reqFields {
					if rf.Num != 68 || rf.WireType != WireBytes {
						continue
					}
					htFields, _ := ParseFields(rf.Bytes)
					for _, hf := range htFields {
						if hf.Num != 1 || hf.WireType != WireBytes {
							continue
						}
						qcFields, _ := ParseFields(hf.Bytes)
						for _, qf := range qcFields {
							switch qf.Num {
							case 2:
								gotQuoted = string(qf.Bytes)
							case 4:
								gotReqID = string(qf.Bytes)
							case 5:
								gotConvID = string(qf.Bytes)
							}
						}
					}
				}
			}
		}
	}
	if gotQuoted != "Линейное преобразование дисперсии" || gotReqID != "r_123" || gotConvID != "c_abc" {
		t.Fatalf("encoded HighlightToAskContext mismatch: quoted=%q req=%q conv=%q", gotQuoted, gotReqID, gotConvID)
	}

	// 2) Decode HighlightToAskContext (#10) from SavedGenerateRequest in ListConversationTurns.
	suq := NewBuilder()
	suq.AppendString(1, "дай пример")
	qc := NewBuilder()
	qc.AppendString(2, "Линейное преобразование дисперсии")
	htac := NewBuilder()
	htac.AppendMessage(1, qc.Bytes())
	sgr := NewBuilder()
	sgr.AppendMessage(1, suq.Bytes())
	sgr.AppendMessage(10, htac.Bytes())
	turn := NewBuilder()
	turn.AppendMessage(3, sgr.Bytes())
	resp := NewBuilder()
	resp.AppendMessage(1, turn.Bytes())

	decoded, err := DecodeListConversationTurnsResponse(resp.Bytes())
	if err != nil || len(decoded.Turns) != 1 {
		t.Fatalf("DecodeListConversationTurnsResponse failed: %v", err)
	}
	if decoded.Turns[0].UserText != "дай пример" || decoded.Turns[0].QuotedText != "Линейное преобразование дисперсии" {
		t.Fatalf("decoded turn mismatch: user=%q quoted=%q", decoded.Turns[0].UserText, decoded.Turns[0].QuotedText)
	}
}
