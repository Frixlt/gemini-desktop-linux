package proto

import (
	"fmt"
	"strings"
)

// DecodeExecuteRemoteToolsResponse parses ExecuteRemoteToolsResponse (0x9e46950).
func DecodeExecuteRemoteToolsResponse(data []byte) (*RemoteToolServerEvent, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, err
	}
	ev := &RemoteToolServerEvent{}
	for _, f := range fields {
		switch f.Num {
		case 1: // connect_ack (RemoteToolConnectResponse)
			ev.ConnectAck = true
			cf, _ := ParseFields(f.Bytes)
			for _, c := range cf {
				if c.Num == 1 && c.WireType == WireVarint {
					ev.Connected = c.Varint != 0
				}
				if c.Num == 2 && c.WireType == WireBytes {
					ev.SessionID = string(c.Bytes)
				}
			}
		case 2: // tool_call (ClientFunctionCallArgs)
			tf, _ := ParseFields(f.Bytes)
			for _, t := range tf {
				if t.Num == 1 && t.WireType == WireBytes {
					call := RemoteFunctionCall{Args: make(map[string]any)}
					callFields, _ := ParseFields(t.Bytes)
					for _, cf := range callFields {
						switch cf.Num {
						case 1:
							call.Name = string(cf.Bytes)
						case 2:
							call.ID = string(cf.Bytes)
						case 3:
							call.Args = DecodeStruct(cf.Bytes)
						}
					}
					ev.FunctionCalls = append(ev.FunctionCalls, call)
				}
			}
		case 3: // session_complete (RemoteToolSessionComplete)
			ev.SessionComplete = true
		case 5: // conversation_id
			ev.ConversationID = string(f.Bytes)
		case 6: // is_local_execution
			if f.WireType == WireVarint {
				ev.IsLocalExecution = f.Varint != 0
			}
		}
	}
	return ev, nil
}

// WakeUpEvent represents a remote tool execution trigger received via Punctual channel or FCM.
type WakeUpEvent struct {
	SessionRoutingKey    string
	RoutingToken         string
	TargetDeviceID       string
	IsLocalExecution     bool
	ScheduledTaskName    string
	IsClientSyncHint     bool
	RefreshDeviceStatus  bool
	RefreshDeviceID      string
	RefreshRemoteEnabled bool
}

func extractConversationKey(s string) string {
	idx := strings.Index(s, "c_")
	if idx < 0 {
		return ""
	}
	sub := s[idx:]
	if slash := strings.IndexByte(sub, '/'); slash > 0 {
		sub = sub[:slash]
	}
	if len(sub) > 2 {
		return sub
	}
	return ""
}

// DecodeWakeUpPayload parses either ClientSyncSignal or RemoteWakeUpPayload.
func DecodeWakeUpPayload(streamID int64, objectPath string, payload []byte) (*WakeUpEvent, error) {
	fields, err := ParseFields(payload)
	if err != nil {
		return nil, err
	}
	ev := &WakeUpEvent{}

	parseRemoteWakeUp := func() bool {
		for _, f := range fields {
			switch f.Num {
			case 1: // tool_dispatch (RemoteToolDispatch)
				if f.WireType == WireBytes {
					subFields, _ := ParseFields(f.Bytes)
					for _, sf := range subFields {
						switch sf.Num {
						case 1:
							if sf.WireType == WireBytes {
								ev.SessionRoutingKey = string(sf.Bytes)
							}
						case 2:
							if sf.WireType == WireBytes {
								ev.RoutingToken = string(sf.Bytes)
							}
						case 3:
							if sf.WireType == WireVarint {
								ev.IsLocalExecution = sf.Varint != 0
							}
						}
					}
				}
			case 2: // scheduled_task (ScheduledTaskTrigger)
				if f.WireType == WireBytes {
					sf, _ := ParseFields(f.Bytes)
					for _, s := range sf {
						if s.Num == 1 && s.WireType == WireBytes {
							ev.ScheduledTaskName = string(s.Bytes)
						}
					}
				}
			case 4: // target_device_id
				if f.WireType == WireBytes {
					ev.TargetDeviceID = string(f.Bytes)
				}
			}
		}
		return ev.SessionRoutingKey != "" || ev.ScheduledTaskName != ""
	}

	if strings.Contains(objectPath, "remote-tool-wakeup") {
		if parseRemoteWakeUp() {
			return ev, nil
		}
		return nil, fmt.Errorf("no valid RemoteWakeUpPayload fields (stream=%d, path=%s)", streamID, objectPath)
	}

	// Try parsing ClientSyncSignal
	var actionNums []uint32
	hintConvKey := extractConversationKey(objectPath)
	for _, f := range fields {
		if f.Num == 1 && f.WireType == WireBytes { // repeated ClientAction
			subFields, _ := ParseFields(f.Bytes)
			logUnknownFieldsIfDebug("ClientSyncAction", subFields, knownClientSyncActionFields)
			for _, sf := range subFields {
				actionNums = append(actionNums, sf.Num)
				switch sf.Num {
				case 1, 21: // RefreshConversation (1), RefreshConversationsMetadata (21)
					if sf.WireType == WireBytes && hintConvKey == "" {
						af, _ := ParseFields(sf.Bytes)
						for _, a := range af {
							if a.Num == 1 && a.WireType == WireBytes {
								if k := extractConversationKey(string(a.Bytes)); k != "" {
									hintConvKey = k
								}
							}
						}
					}
				case 25: // WakeUpForRemoteTool
					if sf.WireType == WireBytes {
						wf, _ := ParseFields(sf.Bytes)
						for _, w := range wf {
							switch w.Num {
							case 1:
								ev.SessionRoutingKey = string(w.Bytes)
							case 2:
								ev.RoutingToken = string(w.Bytes)
							case 4:
								ev.TargetDeviceID = string(w.Bytes)
							}
						}
					}
				case 27: // RefreshDeviceStatus
					if sf.WireType == WireBytes {
						df, _ := ParseFields(sf.Bytes)
						ev.RefreshDeviceStatus = true
						for _, d := range df {
							if d.Num == 1 && d.WireType == WireBytes {
								ev.RefreshDeviceID = string(d.Bytes)
							} else if d.Num == 3 && d.WireType == WireVarint {
								ev.RefreshRemoteEnabled = d.Varint != 0
							}
						}
					}
				}
			}
		}
	}
	if ev.SessionRoutingKey != "" || ev.RefreshDeviceStatus {
		return ev, nil
	}
	if hintConvKey != "" {
		return &WakeUpEvent{
			SessionRoutingKey: hintConvKey,
			IsClientSyncHint:  true,
		}, nil
	}
	if len(actionNums) > 0 {
		return nil, fmt.Errorf("received generic ClientSync action (stream=%d, path=%s, actions=%v)", streamID, objectPath, actionNums)
	}
	return nil, fmt.Errorf("no valid WakeUp fields (stream=%d, path=%s)", streamID, objectPath)
}

// buildPunctualHeader creates Punctual Header { 1: version=9, 2: library=10 (XPLAT) }.
func buildPunctualHeader() []byte {
	hdr := NewBuilder()
	hdr.AppendInt32(1, 9)
	hdr.AppendInt32(2, 10)
	return hdr.Bytes()
}

// buildPunctualPointWatchRequest creates a WatchRequest for a single ObjectId (point).
func buildPunctualPointWatchRequest(project, partStr string) []byte {
	proj := NewBuilder()
	proj.AppendString(1, project)

	owner := NewBuilder()
	owner.AppendBool(2, true) // is_private_to_user = true

	part := NewBuilder()
	part.AppendString(1, partStr)

	objPath := NewBuilder()
	objPath.AppendMessage(1, part.Bytes())

	objID := NewBuilder()
	objID.AppendMessage(1, proj.Bytes())
	objID.AppendMessage(2, owner.Bytes())
	objID.AppendMessage(3, objPath.Bytes())

	watchReq := NewBuilder()
	watchReq.AppendMessage(2, objID.Bytes())
	watchReq.AppendMessage(4, buildPunctualHeader())
	watchReq.AppendBool(8, true) // start_time_chosen_by_punctual = true
	watchReq.AppendInt32(9, 1)   // stream_initiation_reason = INITIAL_WATCH
	return watchReq.Bytes()
}

// buildPunctualPrefixWatchRequest creates a WatchRequest for an ObjectIdPrefix (prefix).
func buildPunctualPrefixWatchRequest(project, partStr string) []byte {
	proj := NewBuilder()
	proj.AppendString(1, project)

	owner := NewBuilder()
	owner.AppendBool(2, true) // is_private_to_user = true

	part := NewBuilder()
	part.AppendString(1, partStr)

	objPath := NewBuilder()
	objPath.AppendMessage(1, part.Bytes())

	prefix := NewBuilder()
	prefix.AppendMessage(1, proj.Bytes())
	prefix.AppendMessage(2, owner.Bytes())
	prefix.AppendMessage(3, objPath.Bytes())

	watchReq := NewBuilder()
	watchReq.AppendMessage(4, buildPunctualHeader())
	watchReq.AppendMessage(6, prefix.Bytes())
	watchReq.AppendBool(8, true) // start_time_chosen_by_punctual = true
	watchReq.AppendInt32(9, 1)   // stream_initiation_reason = INITIAL_WATCH
	return watchReq.Bytes()
}

// EncodeChooseServerRequest encodes Signaler Punctual ChooseServerRequest (field 1: WatchRequest).
func EncodeChooseServerRequest(project, path string) []byte {
	b := NewBuilder()
	b.AppendMessage(1, buildPunctualPointWatchRequest(project, path))
	return b.Bytes()
}

// DecodeChooseServerResponse extracts gsessionid (field 1) from ChooseServerResponse.
func DecodeChooseServerResponse(data []byte) (string, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return "", err
	}
	for _, f := range fields {
		if f.Num == 1 && f.WireType == WireBytes {
			return string(f.Bytes), nil
		}
	}
	return "", fmt.Errorf("gsessionid not found in ChooseServerResponse")
}

// EncodeMultiWatchRequestBatch creates a Punctual `/punctual/multi-watch/channel` subscription request batch.
func EncodeMultiWatchRequestBatch(project string) []byte {
	if strings.TrimSpace(project) == "" {
		project = "assistant-bard"
	}
	streams := []struct {
		id  int64
		req []byte
	}{
		{1, buildPunctualPointWatchRequest(project, "bard-client-sync")},
		{2, buildPunctualPrefixWatchRequest(project, "remote-tool-wakeup")},
		{5, buildPunctualPrefixWatchRequest(project, "bard-client-sync")},
		{7, buildPunctualPointWatchRequest(project, "remote-tool-wakeup")},
	}

	batch := NewBuilder()
	for _, s := range streams {
		req := NewBuilder()
		req.AppendInt64Always(1, s.id)
		req.AppendMessage(2, s.req)
		req.AppendInt32(4, 3) // affinitization = 3
		batch.AppendMessage(1, req.Bytes())
	}
	return batch.Bytes()
}

// PunctualObjectChange represents a single ObjectChange inside MultiWatchResponseBatch.
type PunctualObjectChange struct {
	StreamID   int64
	ObjectPath string
	Payload    []byte
}

func parseObjectPath(data []byte) string {
	fields, err := ParseFields(data)
	if err != nil {
		return ""
	}
	var parts []string
	for _, f := range fields {
		if f.Num == 1 && f.WireType == WireBytes { // Part { 1: string }
			pf, perr := ParseFields(f.Bytes)
			if perr == nil {
				for _, p := range pf {
					if p.Num == 1 && p.WireType == WireBytes {
						parts = append(parts, string(p.Bytes))
					}
				}
			}
		} else if (f.Num == 3 || f.Num == 4) && f.WireType == WireBytes {
			parts = append(parts, string(f.Bytes))
		}
	}
	return strings.Join(parts, "/")
}

func parseObjectChange(streamID int64, data []byte) (PunctualObjectChange, bool) {
	change := PunctualObjectChange{StreamID: streamID}
	cf, err := ParseFields(data)
	if err != nil {
		return change, false
	}
	for _, c := range cf {
		switch c.Num {
		case 2: // bytes payload
			if c.WireType == WireBytes {
				change.Payload = c.Bytes
			}
		case 6: // ObjectPath object_path
			if c.WireType == WireBytes {
				change.ObjectPath = parseObjectPath(c.Bytes)
			}
		}
	}
	return change, len(change.Payload) > 0
}

// DecodeMultiWatchResponseBatch extracts all ObjectChanges and whether a reconnect is needed from MultiWatchResponseBatch.
func DecodeMultiWatchResponseBatch(data []byte) ([]PunctualObjectChange, bool, error) {
	changes, _, needsReconnect, err := DecodeMultiWatchResponseBatchWithActivity(data)
	return changes, needsReconnect, err
}
