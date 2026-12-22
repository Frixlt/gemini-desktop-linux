package proto

import (
	"math"
	"testing"
)

func TestEncodeDesktopDeviceInfoWithSkillDeclarationsAndMcpTools(t *testing.T) {
	encoded := EncodeDesktopDeviceInfo(DesktopDeviceParams{
		DeviceID:   "TEST-DEVICE-ID",
		DeviceName: "linux-workstation",
		BundledMcp: []BundledMcpServerInfo{
			{
				ServerID:        "git",
				Enabled:         true,
				ManifestVersion: 2,
				Tools: []BundledMcpToolInfo{
					{Name: "git_status", SchemaHash: 12345},
				},
			},
		},
		SkillDeclarations: []SkillDeclarationInfo{
			{
				SkillNamespace: "user",
				Name:           "deploy-test",
				Description:    "Automate deployment tests",
				Content:        "# Deploy Test\nsteps...",
			},
		},
	})

	fields, err := ParseFields(encoded)
	if err != nil {
		t.Fatalf("ParseFields failed: %v", err)
	}
	var gotMCP, gotSkill bool
	for _, f := range fields {
		switch f.Num {
		case 10:
			sub, err := ParseFields(f.Bytes)
			if err != nil {
				t.Fatalf("failed to parse bundled_mcp_servers: %v", err)
			}
			var serverID string
			var manifestVer uint64
			var toolName string
			var schemaHash uint64
			for _, sf := range sub {
				switch sf.Num {
				case 1:
					serverID = string(sf.Bytes)
				case 2:
					manifestVer = sf.Varint
				case 3:
					tf, _ := ParseFields(sf.Bytes)
					for _, tsub := range tf {
						if tsub.Num == 1 {
							toolName = string(tsub.Bytes)
						} else if tsub.Num == 2 {
							schemaHash = tsub.Varint
						}
					}
				}
			}
			if serverID != "git" || manifestVer != 2 || toolName != "git_status" || schemaHash != 12345 {
				t.Fatalf("bundled_mcp_servers mismatch: id=%q ver=%d tool=%q hash=%d", serverID, manifestVer, toolName, schemaHash)
			}
			gotMCP = true
		case 11:
			sub, err := ParseFields(f.Bytes)
			if err != nil {
				t.Fatalf("failed to parse skill_declarations: %v", err)
			}
			var ns, name, desc, content string
			for _, sf := range sub {
				switch sf.Num {
				case 1:
					ns = string(sf.Bytes)
				case 2:
					name = string(sf.Bytes)
				case 3:
					desc = string(sf.Bytes)
				case 4:
					content = string(sf.Bytes)
				}
			}
			if ns != "user" || name != "deploy-test" || desc != "Automate deployment tests" || content != "# Deploy Test\nsteps..." {
				t.Fatalf("skill_declarations mismatch: ns=%q name=%q desc=%q content=%q", ns, name, desc, content)
			}
			gotSkill = true
		}
	}
	if !gotMCP || !gotSkill {
		t.Fatalf("missing fields 10/11: gotMCP=%v gotSkill=%v", gotMCP, gotSkill)
	}
}

func TestBranchConversationCodec(t *testing.T) {
	meta := EncodeChatRequestMetadata("en-US", "UTC", "DEV-1")
	req := EncodeBranchConversationRequest(meta, "c_orig", "r_turn1", "rc_resp1")
	fields, err := ParseFields(req)
	if err != nil {
		t.Fatalf("failed to parse request: %v", err)
	}
	got := map[uint32]string{}
	hasMeta := false
	for _, f := range fields {
		if f.Num == 1000 && f.WireType == WireBytes && len(f.Bytes) > 0 {
			hasMeta = true
		} else if f.WireType == WireBytes {
			got[f.Num] = string(f.Bytes)
		}
	}
	if got[1] != "c_orig" || got[2] != "r_turn1" || got[3] != "rc_resp1" || !hasMeta {
		t.Fatalf("BranchConversation request encoding mismatch: got=%v hasMeta=%v", got, hasMeta)
	}

	conv := NewBuilder()
	conv.AppendString(1, "c_branched")
	conv.AppendString(2, "Branched Chat")
	conv.AppendBool(3, true)
	resp := NewBuilder()
	resp.AppendMessage(1, conv.Bytes())

	summary, err := DecodeBranchConversationResponse(resp.Bytes())
	if err != nil {
		t.Fatalf("failed to decode response: %v", err)
	}
	if summary.ConversationID != "c_branched" || summary.Title != "Branched Chat" || !summary.Pinned {
		t.Fatalf("branched conversation summary mismatch: %+v", summary)
	}
}

func TestListSkillsAndSetSkillEnabledCodec(t *testing.T) {
	meta := EncodeChatRequestMetadata("en-US", "UTC", "DEV-1")
	req := EncodeListSkillsRequest(meta, true, 25, "tok_2")
	fields, err := ParseFields(req)
	if err != nil {
		t.Fatalf("failed to parse ListSkills request: %v", err)
	}
	var gotMeta, gotInc bool
	var gotPage uint64
	var gotTok string
	for _, f := range fields {
		switch f.Num {
		case 1:
			gotMeta = len(f.Bytes) > 0
		case 2:
			gotInc = f.Varint == 1
		case 3:
			gotPage = f.Varint
		case 4:
			gotTok = string(f.Bytes)
		}
	}
	if !gotMeta || !gotInc || gotPage != 25 || gotTok != "tok_2" {
		t.Fatalf("ListSkills request mismatch: meta=%v inc=%v page=%d tok=%q", gotMeta, gotInc, gotPage, gotTok)
	}

	ts := NewBuilder()
	ts.AppendInt64(1, 1795000000)
	sk := NewBuilder()
	sk.AppendString(1, "skill_01")
	sk.AppendString(2, "Code Reviewer")
	sk.AppendString(3, "Automate PR reviews")
	sk.AppendString(4, "Review the diff")
	sk.AppendBool(5, true)
	sk.AppendString(6, "blob_abc")
	sk.AppendString(8, "# SKILL.md")
	sk.AppendMessage(10, ts.Bytes())
	sk.AppendBool(13, true)
	sk.AppendString(14, "v2")
	sk.AppendInt32(15, 1)
	sk.AppendInt32(16, 2)

	resp := NewBuilder()
	resp.AppendMessage(1, sk.Bytes())
	resp.AppendString(3, "next_cursor")

	listRes, err := DecodeListSkillsResponse(resp.Bytes())
	if err != nil {
		t.Fatalf("failed to decode ListSkills response: %v", err)
	}
	if listRes.NextPageToken != "next_cursor" || len(listRes.Skills) != 1 {
		t.Fatalf("ListSkills response mismatch: %+v", listRes)
	}
	s0 := listRes.Skills[0]
	if s0.SkillID != "skill_01" || s0.DisplayName != "Code Reviewer" || !s0.Enabled || !s0.IsShared || s0.UpdatedAtUnix != 1795000000 {
		t.Fatalf("skill field mismatch: %+v", s0)
	}

	setReq := EncodeSetSkillEnabledRequest(meta, "skill_01", false)
	setFields, err := ParseFields(setReq)
	if err != nil {
		t.Fatalf("failed to parse SetSkillEnabled request: %v", err)
	}
	var gotID string
	var gotSetMeta bool
	for _, f := range setFields {
		if f.Num == 1 {
			gotID = string(f.Bytes)
		} else if f.Num == 3 && len(f.Bytes) > 0 {
			gotSetMeta = true
		}
	}
	if gotID != "skill_01" || !gotSetMeta {
		t.Fatalf("SetSkillEnabled request mismatch: id=%q meta=%v", gotID, gotSetMeta)
	}

	setResp := NewBuilder()
	setResp.AppendMessage(1, sk.Bytes())
	updated, err := DecodeSetSkillEnabledResponse(setResp.Bytes())
	if err != nil || updated.SkillID != "skill_01" {
		t.Fatalf("failed to decode SetSkillEnabled response: %+v, err=%v", updated, err)
	}
}

func TestCheckGeminiQuotaCodec(t *testing.T) {
	meta := EncodeChatRequestMetadata("en-US", "UTC", "DEV-1")
	req := EncodeCheckGeminiQuotaRequest(meta, []QuotaContext{{Mode: 2, Action: 1, UserTier: 3}}, 1795000000000)
	reqFields, err := ParseFields(req)
	if err != nil {
		t.Fatalf("failed to parse CheckGeminiQuota request: %v", err)
	}
	var gotCtx, gotMeta bool
	var gotTime uint64
	for _, f := range reqFields {
		switch f.Num {
		case 2:
			gotCtx = len(f.Bytes) > 0
		case 3:
			gotTime = f.Varint
		case 1000:
			gotMeta = len(f.Bytes) > 0
		}
	}
	if !gotCtx || !gotMeta || gotTime != 1795000000000 {
		t.Fatalf("CheckGeminiQuota request mismatch: ctx=%v time=%d meta=%v", gotCtx, gotTime, gotMeta)
	}

	qctx := NewBuilder()
	qctx.AppendInt32(1, 2)
	qctx.AppendInt32(2, 1)
	ts := NewBuilder()
	ts.AppendInt64(1, 1795010000)
	snack := NewBuilder()
	snack.AppendString(1, "Quota notice banner")
	disc := NewBuilder()
	disc.AppendString(1, "80% remaining")
	banner := NewBuilder()
	banner.AppendMessage(2, snack.Bytes())
	banner.AppendMessage(3, disc.Bytes())

	qi := NewBuilder()
	qi.AppendMessage(1, qctx.Bytes())
	qi.AppendInt32(2, 1)
	qi.AppendInt32(4, 80)
	qi.AppendMessage(5, ts.Bytes())
	// fixed32 float fields 7 & 8
	qi.buf = appendFixed32Field(qi.buf, 7, math.Float32bits(40.5))
	qi.buf = appendFixed32Field(qi.buf, 8, math.Float32bits(50.0))
	qi.AppendMessage(1000, banner.Bytes())

	resp := NewBuilder()
	resp.AppendMessage(1, qi.Bytes())
	resp.AppendString(3, "gemini_4_neon")

	res, err := DecodeCheckGeminiQuotaResponse(resp.Bytes())
	if err != nil {
		t.Fatalf("failed to decode CheckGeminiQuota response: %v", err)
	}
	if res.BestBardModeForNextTurn != "gemini_4_neon" || len(res.Quotas) != 1 {
		t.Fatalf("CheckGeminiQuota response mismatch: %+v", res)
	}
	q0 := res.Quotas[0]
	if q0.Percentage != 80 || q0.AvailableQuota != 40.5 || q0.MaxQuota != 50.0 ||
		q0.NextRefillAtUnix != 1795010000 || q0.BannerText != "Quota notice banner" || q0.SubtitleText != "80% remaining" {
		t.Fatalf("quota entry decode mismatch: %+v", q0)
	}
}

func appendFixed32Field(b []byte, fieldNum uint32, v uint32) []byte {
	tag := (fieldNum << 3) | WireFixed32
	b = append(b, byte(tag))
	return append(b, byte(v), byte(v>>8), byte(v>>16), byte(v>>24))
}
