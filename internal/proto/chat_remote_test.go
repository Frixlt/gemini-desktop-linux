package proto

import "testing"

func TestEncodeProcessQueryFrames_AgentTaskAndRemoteDeviceTarget(t *testing.T) {
	meta := EncodeChatRequestMetadata("en-US", "UTC", "11111111-2222-4333-8444-5555555555aa")
	f1, _, _ := EncodeProcessQueryFrames(meta, ChatQueryParams{
		Text:                "Check the hostname",
		AgentTask:           true,
		TargetDeviceID:      "11111111-2222-4333-8444-5555555555aa",
		TargetDeviceName:    "test-linux-host",
		TargetDeliveryToken: "tok-123",
	})

	top, err := ParseFields(f1)
	if err != nil {
		t.Fatalf("failed to parse f1: %v", err)
	}
	var initBytes []byte
	for _, f := range top {
		if f.Num == extProcessQueryInitialReq {
			initBytes = f.Bytes
		}
	}
	if len(initBytes) == 0 {
		t.Fatal("ProcessQueryInitialRequest is empty")
	}

	initFields, _ := ParseFields(initBytes)
	var genFeatBytes []byte
	for _, f := range initFields {
		if f.Num == extClientGenerateFeature {
			genFeatBytes = f.Bytes
		}
	}
	genFeatFields, _ := ParseFields(genFeatBytes)
	var genReqBytes []byte
	for _, f := range genFeatFields {
		if f.Num == 1 {
			genReqBytes = f.Bytes
		}
	}

	genReqFields, _ := ParseFields(genReqBytes)
	var sawAgentChat bool
	var featureMode uint64
	var targetBytes []byte
	for _, f := range genReqFields {
		if f.Num == 26 && f.WireType == WireVarint {
			featureMode = f.Varint
		}
		if f.Num == 49 && f.Varint == 1 {
			sawAgentChat = true
		}
		if f.Num == 51 && f.WireType == WireBytes {
			targetBytes = f.Bytes
		}
	}
	if featureMode != uint64(FeatureModeJanusRemy) {
		t.Fatalf("ClientGenerateRequest field 26 (user_selected_feature_mode) mismatch: got=%d want=%d", featureMode, FeatureModeJanusRemy)
	}
	if !sawAgentChat {
		t.Fatal("ClientGenerateRequest field 49 (is_agent_chat) is not set")
	}
	if len(targetBytes) == 0 {
		t.Fatal("ClientGenerateRequest field 51 (remote_device_target) is empty")
	}

	targetFields, _ := ParseFields(targetBytes)
	var gotID, gotName, gotToken string
	var gotType uint64
	for _, tf := range targetFields {
		switch tf.Num {
		case 1:
			gotID = string(tf.Bytes)
		case 2:
			gotName = string(tf.Bytes)
		case 4:
			gotToken = string(tf.Bytes)
		case 7:
			gotType = tf.Varint
		}
	}
	if gotID != "11111111-2222-4333-8444-5555555555AA" {
		t.Fatalf("device_id mismatch: %q", gotID)
	}
	if gotName != "test-linux-host" || gotToken != "tok-123" || gotType != uint64(RemoteDeviceTypeMacOS) {
		t.Fatalf("remote_device_target field mismatch: name=%q token=%q type=%d", gotName, gotToken, gotType)
	}
}

func TestEncodeProcessQueryFrames_LocalSessionOmitsDeliveryToken(t *testing.T) {
	meta := EncodeChatRequestMetadata("en-US", "UTC", "11111111-2222-4333-8444-5555555555aa")
	f1, _, _ := EncodeProcessQueryFrames(meta, ChatQueryParams{
		Text:                 "Local session test",
		AgentTask:            true,
		TargetDeviceID:       "11111111-2222-4333-8444-5555555555aa",
		TargetDeviceName:     "test-linux-host",
		TargetDeliveryToken:  "should-be-omitted",
		TargetIsLocalSession: true,
	})

	top, err := ParseFields(f1)
	if err != nil {
		t.Fatalf("failed to parse f1: %v", err)
	}
	var targetBytes []byte
	for _, f := range top {
		if f.Num != extProcessQueryInitialReq {
			continue
		}
		initFields, _ := ParseFields(f.Bytes)
		for _, inf := range initFields {
			if inf.Num != extClientGenerateFeature {
				continue
			}
			gf, _ := ParseFields(inf.Bytes)
			for _, g := range gf {
				if g.Num != 1 {
					continue
				}
				grf, _ := ParseFields(g.Bytes)
				for _, rf := range grf {
					if rf.Num == 51 {
						targetBytes = rf.Bytes
					}
				}
			}
		}
	}
	if len(targetBytes) == 0 {
		t.Fatal("remote_device_target is empty")
	}
	tfs, _ := ParseFields(targetBytes)
	var sawLocal, sawToken bool
	for _, tf := range tfs {
		switch tf.Num {
		case 4:
			sawToken = true
		case 5:
			sawLocal = tf.Varint == 1
		}
	}
	if !sawLocal {
		t.Fatal("is_local_session (field 5) was not set to true")
	}
	if sawToken {
		t.Fatal("delivery_token (field 4) was not omitted in local session mode")
	}
}

func TestDecodeExecuteRemoteToolsResponse_IsLocalExecution(t *testing.T) {
	ack := NewBuilder()
	ack.AppendBool(1, true)
	ack.AppendString(2, "sess_local")
	resp := NewBuilder()
	resp.AppendMessage(1, ack.Bytes())
	resp.AppendBool(6, true)

	ev, err := DecodeExecuteRemoteToolsResponse(resp.Bytes())
	if err != nil {
		t.Fatalf("decode failed: %v", err)
	}
	if !ev.ConnectAck || !ev.Connected || ev.SessionID != "sess_local" || !ev.IsLocalExecution {
		t.Fatalf("unexpected decode result: %+v", ev)
	}
}

func TestDecodeClientGenerateResponse_StatusAndRemoteDeviceTarget(t *testing.T) {
	toolCall := NewBuilder()
	toolCall.AppendString(1, "Checking the hostname")
	toolCall.AppendString(2, "Run hostname")
	toolCall.AppendString(3, "run_command")
	toolCall.AppendString(5, "run_command")
	toolCall.AppendString(10, "tc_1")

	remy := NewBuilder()
	remy.AppendMessage(1, toolCall.Bytes())
	remy.AppendString(9, "Check host")

	statusUpd := NewBuilder()
	statusUpd.AppendString(1, "Running command on remote PC")
	statusUpd.AppendMessage(13, remy.Bytes())

	savedTarget := NewBuilder()
	savedTarget.AppendString(1, "11111111-2222-4333-8444-5555555555AA")
	savedTarget.AppendString(2, "test-linux-host")
	savedTarget.AppendInt32(3, RemoteDeviceTypeMacOS)

	genResp := NewBuilder()
	genResp.AppendMessage(6, statusUpd.Bytes())
	genResp.AppendMessage(34, savedTarget.Bytes())

	ch := decodeClientGenerateResponse(genResp.Bytes())
	if ch.StatusText != "Running command on remote PC" {
		t.Fatalf("StatusText mismatch: %q", ch.StatusText)
	}
	if ch.TargetDeviceName != "test-linux-host" {
		t.Fatalf("TargetDeviceName mismatch: %q", ch.TargetDeviceName)
	}
	if len(ch.ToolActivities) != 1 || ch.ToolActivities[0].Name != "run_command" || ch.ToolActivities[0].Summary != "Run hostname" {
		t.Fatalf("ToolActivities mismatch: %+v", ch.ToolActivities)
	}
}
