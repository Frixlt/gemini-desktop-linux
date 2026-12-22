package proto

import (
	"fmt"
	"strings"
)

// EncodeProcessQueryFrames generates the 3 ProcessQuery frame payloads (initial, prefetch, commit).
func EncodeProcessQueryFrames(metadata []byte, p ChatQueryParams) (frame1, frame2, frame3 []byte) {
	locale := p.Locale
	if locale == "" {
		locale = "en-US"
	}

	uq := NewBuilder()
	uq.AppendString(1, p.Text)
	for _, att := range p.Attachments {
		if att.DriveResourceID != "" {
			drv := NewBuilder()
			drv.AppendString(1, att.DriveResourceID)
			uqa := NewBuilder()
			uqa.AppendString(2, att.Name)
			uqa.AppendMessage(5, drv.Bytes()) // DriveFile
			uq.AppendMessage(3, uqa.Bytes())
			continue
		}
		if len(att.RawData) > 0 && att.BlobID == "" {
			fileSource := att.FileSource
			if fileSource == FileSourceUnspecified || fileSource == FileSourceUserUploaded {
				fileSource = FileSourceScreenContext
			}
			frc := NewBuilder()
			frc.AppendBytes(1, att.RawData)
			frc.AppendString(2, att.MimeType)
			frc.AppendInt32(3, fileSource)

			uqa := NewBuilder()
			uqa.AppendString(2, att.Name)
			uqa.AppendMessage(11, frc.Bytes()) // file_raw_contents
			uq.AppendMessage(3, uqa.Bytes())
			continue
		}
		if att.BlobID == "" {
			continue
		}
		blob := NewBuilder()
		blob.AppendString(1, att.BlobID)
		blob.AppendInt32(2, att.FileType)
		blob.AppendString(3, att.MimeType)
		blob.AppendInt32(4, att.FileSource)
		if att.CacheKey != "" {
			blob.AppendString(5, att.CacheKey)
		}

		uqa := NewBuilder()
		uqa.AppendMessage(1, blob.Bytes())
		uqa.AppendString(2, att.Name)
		uq.AppendMessage(3, uqa.Bytes())
	}

	loc := NewBuilder()
	loc.AppendString(1, locale)

	genReq := NewBuilder()
	genReq.AppendMessage(1, uq.Bytes())
	genReq.AppendMessage(2, loc.Bytes())

	if p.ConversationID != "" || p.ParentRequestID != "" || p.ParentResponseID != "" {
		ids := NewBuilder()
		ids.AppendString(1, p.ConversationID)
		ids.AppendString(2, p.ParentRequestID)
		ids.AppendString(3, p.ParentResponseID)
		genReq.AppendMessage(4, ids.Bytes())
	}

	genReq.AppendBool(5, true) // enable_token_streaming
	genReq.AppendMessage(13, metadata)
	genReq.AppendInt32(18, RobinModeClassic)
	genReq.AppendString(20, p.BotID)
	featureMode := p.FeatureMode
	if featureMode == 0 && p.AgentTask {
		featureMode = FeatureModeJanusRemy
	}
	if featureMode != 0 {
		genReq.AppendInt32(26, featureMode) // user_selected_feature_mode
	}
	genReq.AppendBool(31, p.Temporary)
	genReq.AppendBool(38, p.SkipThinking)
	genReq.AppendInt32(47, p.ModeCategory)
	genReq.AppendInt32(48, p.ThinkingLevel)
	if p.AgentTask {
		genReq.AppendBool(49, true) // is_agent_chat
	}
	if p.AgentDirectMessage {
		genReq.AppendBool(61, true) // is_agent_direct_message (1.156 Monothread Agent)
	}
	if strings.TrimSpace(p.TargetDeviceID) != "" {
		rdt := NewBuilder()
		rdt.AppendString(1, strings.ToUpper(strings.TrimSpace(p.TargetDeviceID)))
		rdt.AppendString(2, p.TargetDeviceName)
		if len(p.TargetDesktopInfoRaw) > 0 {
			rdt.AppendMessage(3, p.TargetDesktopInfoRaw)
		}
		if p.TargetIsLocalSession {
			// In local session mode, omit delivery_token (field 4) and set only is_local_session (field 5).
			rdt.AppendBool(5, true)
		} else {
			rdt.AppendString(4, p.TargetDeliveryToken)
		}
		rdt.AppendInt32(7, RemoteDeviceTypeMacOS)
		genReq.AppendMessage(51, rdt.Bytes()) // remote_device_target
	}
	genReq.AppendString(66, p.ModeVariantID)
	if qt := strings.TrimSpace(p.QuotedText); qt != "" {
		qc := NewBuilder()
		qc.AppendString(2, qt)
		if pr := strings.TrimSpace(p.ParentRequestID); pr != "" {
			qc.AppendString(4, pr)
		}
		if cid := strings.TrimSpace(p.ConversationID); cid != "" {
			qc.AppendString(5, cid)
		}
		htac := NewBuilder()
		htac.AppendMessage(1, qc.Bytes())
		genReq.AppendMessage(68, htac.Bytes()) // highlight_to_ask_context
	}
	genReq.AppendString(70, p.ProjectID)

	genFeat := NewBuilder()
	genFeat.AppendMessage(1, genReq.Bytes()) // template

	initReq := NewBuilder()
	initReq.AppendMessage(1, metadata)
	initReq.AppendMessage(extClientGenerateFeature, genFeat.Bytes())
	initReq.AppendMessage(extPrefetchInputFeature, nil)
	initReq.AppendMessage(extHalfCloseFeature, nil)

	f1 := NewBuilder()
	f1.AppendInt32(1, 1) // turn_sequence_number
	f1.AppendMessage(extProcessQueryInitialReq, initReq.Bytes())

	prefetch := NewBuilder()
	prefetch.AppendString(1, p.Text) // query
	f2 := NewBuilder()
	f2.AppendInt32(1, 1)
	f2.AppendMessage(extPrefetchInputReq, prefetch.Bytes())

	commit := NewBuilder()
	commit.AppendMessage(2, nil) // commit = google.protobuf.Empty
	f3 := NewBuilder()
	f3.AppendInt32(1, 1)
	f3.AppendMessage(extPrefetchInputReq, commit.Bytes())

	return f1.Bytes(), f2.Bytes(), f3.Bytes()
}

// RemoteToolActivity represents tool-call progress reported by the server during an agent task run.
type RemoteToolActivity struct {
	ID            string   `json:"id,omitempty"`
	Name          string   `json:"name"`
	Action        string   `json:"action,omitempty"`
	Summary       string   `json:"summary,omitempty"`
	Explanation   string   `json:"explanation,omitempty"`
	Namespace     string   `json:"namespace,omitempty"`
	ToolName      string   `json:"tool_name,omitempty"`
	PolicyBlocked bool     `json:"policy_blocked,omitempty"`
	Command       string   `json:"command,omitempty"`
	Output        string   `json:"output,omitempty"`
	Detail        string   `json:"detail,omitempty"`
	DurationMs    int64    `json:"duration_ms,omitempty"`
	Failed        bool     `json:"failed,omitempty"`
	ViewedImages  []string `json:"viewed_images,omitempty"`
	SearchResults []string `json:"search_results,omitempty"`
}

// IsClientTool reports whether this tool activity is a local PC remote tool (client namespace).
func (a RemoteToolActivity) IsClientTool() bool {
	return a.Namespace == "client"
}

// ChatStreamChunk represents a single response event decoded from the ProcessQuery stream.
type ChatStreamChunk struct {
	Type                string                  `json:"type"` // initial, identifiers, data, end_of_data, half_close
	ConversationID      string                  `json:"conversation_id,omitempty"`
	RequestID           string                  `json:"request_id,omitempty"`
	ResponseID          string                  `json:"response_id,omitempty"`
	Text                string                  `json:"text,omitempty"`
	Delta               string                  `json:"delta,omitempty"`
	Thoughts            string                  `json:"thoughts,omitempty"`
	ThoughtsDelta       string                  `json:"thoughts_delta,omitempty"`
	StatusText          string                  `json:"status_text,omitempty"`
	ToolActivities      []RemoteToolActivity    `json:"tool_activities,omitempty"`
	Artifacts           []TurnArtifact          `json:"artifacts,omitempty"`
	FollowUp            *FollowUpPrompt         `json:"follow_up,omitempty"`
	Elicitations        *ElicitationsGroup      `json:"elicitations,omitempty"`
	ConfirmationRequest *ToolConfirmation       `json:"confirmation_request,omitempty"`
	TargetDeviceName    string                  `json:"target_device_name,omitempty"`
	Title               string                  `json:"title,omitempty"`
	ModelAttribution    string                  `json:"model,omitempty"`
	ModelDisplayName    string                  `json:"model_display_name,omitempty"`
	BardModeID          string                  `json:"bard_mode_id,omitempty"`
	CompletenessState   int32                   `json:"completeness_state,omitempty"`
	MemorySaved         bool                    `json:"memory_saved,omitempty"`
	SegmentBreaks       []ResponseSegmentBreak  `json:"segment_breaks,omitempty"`
	CollapsedBrowsers   []CollapsedBrowserBlock `json:"collapsed_browsers,omitempty"`
	ModelFiles          []TurnAttachment        `json:"model_files,omitempty"`
	TreeCompleted       bool                    `json:"done"`
}

// DecodeProcessQueryResponseFrame decodes a single ProcessQueryResponse frame.
func DecodeProcessQueryResponseFrame(data []byte) ([]ChatStreamChunk, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, fmt.Errorf("failed to parse ProcessQueryResponse: %w", err)
	}
	logUnknownFieldsIfDebug("ProcessQueryResponse", fields, knownProcessQueryRespFields)
	var out []ChatStreamChunk
	for _, f := range fields {
		switch f.Num {
		case extProcessQueryInitialResp:
			out = append(out, ChatStreamChunk{Type: "initial"})
		case extContinuationIdentifiersRs:
			cid, rid := decodeContinuationIdentifiers(f.Bytes)
			out = append(out, ChatStreamChunk{
				Type:           "identifiers",
				ConversationID: cid,
				RequestID:      rid,
			})
		case extClientGenerateRespStream:
			sfs, _ := ParseFields(f.Bytes)
			for _, sf := range sfs {
				switch sf.Num {
				case 1: // data: ClientGenerateResponse
					out = append(out, decodeClientGenerateResponse(sf.Bytes))
				case 2: // end_of_data
					out = append(out, ChatStreamChunk{Type: "end_of_data", TreeCompleted: true})
				}
			}
		case extHalfCloseResp:
			out = append(out, ChatStreamChunk{Type: "half_close", TreeCompleted: true})
		}
	}
	return out, nil
}

func decodeContinuationIdentifiers(data []byte) (convID, reqID string) {
	fields, _ := ParseFields(data)
	for _, f := range fields {
		if f.WireType == WireBytes {
			// Search strings inside ContinuationIdentifiers or ResponseIdentifiers
			sub, err := ParseFields(f.Bytes)
			if err == nil && len(sub) > 0 {
				for _, sf := range sub {
					if sf.Num == 1 && sf.WireType == WireBytes && strings.HasPrefix(string(sf.Bytes), "c_") {
						convID = string(sf.Bytes)
					} else if sf.Num == 2 && sf.WireType == WireBytes && strings.HasPrefix(string(sf.Bytes), "r_") {
						reqID = string(sf.Bytes)
					}
				}
			}
			s := string(f.Bytes)
			if convID == "" && strings.HasPrefix(s, "c_") {
				convID = s
			} else if reqID == "" && strings.HasPrefix(s, "r_") {
				reqID = s
			}
		}
	}
	return convID, reqID
}

func decodeClientGenerateResponse(data []byte) ChatStreamChunk {
	chunk := ChatStreamChunk{Type: "data"}
	fields, _ := ParseFields(data)
	logUnknownFieldsIfDebug("ClientGenerateResponse", fields, knownClientGenerateRespFields)
	for _, f := range fields {
		switch f.Num {
		case 1: // repeated ModelResponse (use first candidate)
			if chunk.ResponseID == "" && chunk.Text == "" && f.WireType == WireBytes {
				mr := decodeModelResponse(f.Bytes)
				chunk.ResponseID = mr.ResponseID
				chunk.Text = mr.Text
				chunk.Thoughts = mr.Thoughts
				if len(mr.Artifacts) > 0 {
					chunk.Artifacts = mr.Artifacts
				}
				chunk.FollowUp = mr.FollowUp
				chunk.Elicitations = mr.Elicitations
				chunk.ConfirmationRequest = mr.ConfirmationRequest
				chunk.CompletenessState = mr.CompletenessState
				chunk.MemorySaved = mr.MemorySaved
				if len(mr.SegmentBreaks) > 0 {
					chunk.SegmentBreaks = mr.SegmentBreaks
				}
				if len(mr.CollapsedBrowsers) > 0 {
					chunk.CollapsedBrowsers = mr.CollapsedBrowsers
				}
				if len(mr.ModelFiles) > 0 {
					chunk.ModelFiles = mr.ModelFiles
				}
			}
		case 2: // ResponseIdentifiers
			chunk.ConversationID, chunk.RequestID = decodeResponseIdentifiers(f.Bytes)
		case 4: // TitleUpdate
			tfs, _ := ParseFields(f.Bytes)
			for _, tf := range tfs {
				if tf.Num == 1 && tf.WireType == WireBytes {
					chunk.Title = string(tf.Bytes)
				}
			}
		case 6: // status_update_response (StatusUpdateResponse)
			if f.WireType == WireBytes {
				statusText, activities := decodeStatusUpdateResponse(f.Bytes)
				if statusText != "" {
					chunk.StatusText = statusText
				}
				if len(activities) > 0 {
					chunk.ToolActivities = append(chunk.ToolActivities, activities...)
				}
			}
		case 9: // is_message_tree_completed
			chunk.TreeCompleted = f.Varint != 0
		case 25:
			chunk.BardModeID = string(f.Bytes)
		case 30:
			chunk.ModelAttribution = string(f.Bytes)
		case 52: // model_display_name (1.153)
			if f.WireType == WireBytes {
				chunk.ModelDisplayName = string(f.Bytes)
			}
		case 34: // remote_device_target (SavedRemoteDeviceTarget)
			if f.WireType == WireBytes {
				rfs, _ := ParseFields(f.Bytes)
				for _, rf := range rfs {
					if rf.Num == 2 && rf.WireType == WireBytes {
						chunk.TargetDeviceName = string(rf.Bytes)
					}
				}
			}
		}
	}
	return chunk
}

func decodeStatusUpdateResponse(data []byte) (string, []RemoteToolActivity) {
	statusText, _, activities := decodeStatusUpdateResponseDetail(data)
	return statusText, activities
}

func cleanToolStatusText(raw, toolName string) string {
	s := strings.ReplaceAll(raw, "{tool_logo_placeholder}", "")
	if toolName != "" {
		s = strings.ReplaceAll(s, "{tool_name_placeholder}", toolName)
	} else {
		s = strings.ReplaceAll(s, "{tool_name_placeholder}", "")
	}
	return strings.TrimSpace(strings.Join(strings.Fields(s), " "))
}

func dedupToolActivities(in []RemoteToolActivity) []RemoteToolActivity {
	if len(in) <= 1 {
		return in
	}
	seen := make(map[string]int, len(in))
	out := make([]RemoteToolActivity, 0, len(in))
	for _, a := range in {
		var key string
		if a.ID != "" {
			key = "id:" + a.ID
		} else {
			key = a.ToolName + "\x00" + a.Name + "\x00" + a.Action + "\x00" + a.Summary + "\x00" + a.Explanation + "\x00" + a.Command + "\x00" + a.Detail
		}
		if idx, exists := seen[key]; exists {
			dst := &out[idx]
			if dst.Namespace == "" && a.Namespace != "" {
				dst.Namespace = a.Namespace
			}
			if dst.ToolName == "" && a.ToolName != "" {
				dst.ToolName = a.ToolName
			}
			if dst.Command == "" && a.Command != "" {
				dst.Command = a.Command
			}
			if dst.Output == "" && a.Output != "" {
				dst.Output = a.Output
			}
			if dst.Detail == "" && a.Detail != "" {
				dst.Detail = a.Detail
			}
			if dst.DurationMs == 0 && a.DurationMs > 0 {
				dst.DurationMs = a.DurationMs
			}
			if a.Failed {
				dst.Failed = true
			}
			if len(dst.ViewedImages) == 0 && len(a.ViewedImages) > 0 {
				dst.ViewedImages = append([]string(nil), a.ViewedImages...)
			}
			if len(dst.SearchResults) == 0 && len(a.SearchResults) > 0 {
				dst.SearchResults = append([]string(nil), a.SearchResults...)
			}
			if dst.Explanation == "" && a.Explanation != "" {
				dst.Explanation = a.Explanation
			}
			if dst.Summary == "" && a.Summary != "" {
				dst.Summary = a.Summary
			}
			if dst.Action == "" && a.Action != "" {
				dst.Action = a.Action
			}
			if dst.Name == "" && a.Name != "" {
				dst.Name = a.Name
			}
			if dst.Output != "" || dst.DurationMs > 0 || dst.Command != "" {
				dst.PolicyBlocked = false
			} else if a.PolicyBlocked {
				dst.PolicyBlocked = true
			}
			continue
		}
		seen[key] = len(out)
		out = append(out, a)
	}
	return out
}
