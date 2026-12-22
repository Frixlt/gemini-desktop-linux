package proto

import (
	"encoding/binary"
	"slices"
	"strings"
)

func decodeStatusUpdateResponseDetail(data []byte) (string, string, []RemoteToolActivity) {
	fields, err := ParseFields(data)
	if err != nil {
		return "", "", nil
	}
	var statusText string
	var goalTitle string
	var activities []RemoteToolActivity
	for _, f := range fields {
		switch f.Num {
		case 1: // text
			if f.WireType == WireBytes && len(f.Bytes) > 0 {
				statusText = cleanToolStatusText(string(f.Bytes), "")
			}
		case 2: // general chat tool status (e.g., Google Search)
			if f.WireType != WireBytes {
				continue
			}
			tfs, _ := ParseFields(f.Bytes)
			var act RemoteToolActivity
			for _, tf := range tfs {
				switch tf.Num {
				case 1:
					if tf.WireType == WireBytes {
						act.ID = string(tf.Bytes)
					}
				case 2:
					if tf.WireType == WireBytes {
						mfs, _ := ParseFields(tf.Bytes)
						for _, mf := range mfs {
							if mf.WireType != WireBytes {
								continue
							}
							switch mf.Num {
							case 3:
								act.Name = strings.TrimSpace(string(mf.Bytes))
							case 6:
								act.Summary = string(mf.Bytes)
							}
						}
					}
				}
			}
			if act.Name != "" || act.Summary != "" {
				if act.Name == "" {
					act.Name = "Tool"
				}
				act.Summary = cleanToolStatusText(act.Summary, act.Name)
				activities = append(activities, act)
				if statusText == "" && act.Summary != "" {
					statusText = act.Summary
				}
			}
		case 13: // remy_processing_state
			if f.WireType != WireBytes {
				continue
			}
			rfs, _ := ParseFields(f.Bytes)
			for _, rf := range rfs {
				switch rf.Num {
				case 1: // repeated RemyToolCall
					if rf.WireType != WireBytes {
						continue
					}
					tfs, _ := ParseFields(rf.Bytes)
					var act RemoteToolActivity
					for _, tf := range tfs {
						if tf.WireType != WireBytes {
							continue
						}
						switch tf.Num {
						case 1:
							act.Explanation = string(tf.Bytes)
						case 2:
							act.Summary = string(tf.Bytes)
						case 3:
							act.Action = string(tf.Bytes)
						case 5:
							act.Name = strings.TrimSpace(string(tf.Bytes))
						case 8: // tool identifier submessage: {1: namespace, 2: raw_tool_name} or {1: {1: namespace, 2: raw_tool_name}}
							sub, _ := ParseFields(tf.Bytes)
							for _, sf := range sub {
								if sf.WireType != WireBytes {
									continue
								}
								switch sf.Num {
								case 1:
									if nested, err := ParseFields(sf.Bytes); err == nil && len(nested) > 0 {
										var ns, tn string
										for _, nf := range nested {
											if nf.WireType != WireBytes {
												continue
											}
											switch nf.Num {
											case 1:
												ns = strings.TrimSpace(string(nf.Bytes))
											case 2:
												tn = strings.TrimSpace(string(nf.Bytes))
											}
										}
										if ns != "" || tn != "" {
											if ns != "" {
												act.Namespace = ns
											}
											if tn != "" {
												act.ToolName = tn
											}
											continue
										}
									}
									act.Namespace = strings.TrimSpace(string(sf.Bytes))
								case 2:
									act.ToolName = strings.TrimSpace(string(sf.Bytes))
								}
							}
						case 9:
							if act.ID == "" {
								act.ID = string(tf.Bytes)
							}
						case 10:
							if id := string(tf.Bytes); id != "" {
								act.ID = id
							}
						}
					}
					if act.Name != "" || act.Summary != "" || act.Action != "" || act.ID != "" || act.ToolName != "" || act.Explanation != "" {
						act.Summary = cleanToolStatusText(act.Summary, act.Name)
						act.Explanation = cleanToolStatusText(act.Explanation, act.Name)
						activities = append(activities, act)
					}
				case 4: // model_thought_summary
					if statusText == "" && rf.WireType == WireBytes && len(rf.Bytes) > 0 {
						statusText = cleanToolStatusText(string(rf.Bytes), "")
					}
				case 9: // goal_title (scheduled job/task title)
					if rf.WireType == WireBytes && len(rf.Bytes) > 0 {
						title := strings.TrimSpace(string(rf.Bytes))
						if goalTitle == "" {
							goalTitle = title
						}
						if statusText == "" {
							statusText = title
						}
					}
				case 10: // summary
					if statusText == "" && rf.WireType == WireBytes && len(rf.Bytes) > 0 {
						statusText = cleanToolStatusText(string(rf.Bytes), "")
					}
				}
			}
		}
	}
	if len(activities) > 0 && strings.Contains(statusText, "{tool_") {
		statusText = cleanToolStatusText(statusText, activities[0].Name)
	}
	return statusText, goalTitle, dedupToolActivities(activities)
}

// EncodeAbortGenerationRequest encodes a request to abort an in-progress generation.
func EncodeAbortGenerationRequest(metadata []byte, conversationID, requestID string) []byte {
	ids := NewBuilder()
	ids.AppendString(1, conversationID)
	ids.AppendString(2, requestID)

	b := NewBuilder()
	b.AppendMessage(1, ids.Bytes())
	b.AppendBool(3, true) // partial_response_already_presented
	b.AppendMessage(4, metadata)
	return b.Bytes()
}

// EncodeDeleteConversationRequest encodes a request to delete a conversation.
func EncodeDeleteConversationRequest(metadata []byte, conversationID string) []byte {
	b := NewBuilder()
	b.AppendString(1, conversationID)
	b.AppendMessage(2, metadata)
	return b.Bytes()
}

// EncodeUpdateConversationTitleRequest encodes a request to update a conversation title.
func EncodeUpdateConversationTitleRequest(metadata []byte, conversationID, title string) []byte {
	conv := NewBuilder()
	conv.AppendString(1, conversationID)
	conv.AppendString(2, title)

	mask := NewBuilder()
	mask.AppendString(1, "title")

	b := NewBuilder()
	b.AppendMessage(1, conv.Bytes())
	b.AppendMessage(2, mask.Bytes())
	b.AppendMessage(4, metadata)
	return b.Bytes()
}

// EncodeUpdateConversationPinnedRequest encodes a request to pin or unpin a conversation.
func EncodeUpdateConversationPinnedRequest(metadata []byte, conversationID string, pinned bool) []byte {
	conv := NewBuilder()
	conv.AppendString(1, conversationID)
	conv.AppendBoolAlways(3, pinned)

	mask := NewBuilder()
	mask.AppendString(1, "pinned")

	b := NewBuilder()
	b.AppendMessage(1, conv.Bytes())
	b.AppendMessage(2, mask.Bytes())
	b.AppendMessage(4, metadata)
	return b.Bytes()
}

// EncodeUpdateConversationUnreadRequest encodes a request to update a conversation unread flag.
func EncodeUpdateConversationUnreadRequest(metadata []byte, conversationID string, unread bool) []byte {
	unreadMeta := NewBuilder()
	unreadMeta.AppendBoolAlways(2, unread)

	conv := NewBuilder()
	conv.AppendString(1, conversationID)
	conv.AppendMessage(8, unreadMeta.Bytes())

	mask := NewBuilder()
	mask.AppendString(1, "unread_metadata")

	b := NewBuilder()
	b.AppendMessage(1, conv.Bytes())
	b.AppendMessage(2, mask.Bytes())
	b.AppendMessage(4, metadata)
	return b.Bytes()
}

// BardModeOption represents a Gemini model/mode selectable by the user account.
type BardModeOption struct {
	ID                   string `json:"id"`
	Title                string `json:"title"`
	Description          string `json:"description,omitempty"`
	TitleForPicker       string `json:"title_for_picker,omitempty"`
	DescriptionForPicker string `json:"description_for_picker,omitempty"`
	ModeName             string `json:"mode_name,omitempty"`
	FullModeName         string `json:"full_mode_name,omitempty"`
	BardMode             int32  `json:"bard_mode,omitempty"`
	ModeCategory         int32  `json:"mode_category,omitempty"`
	InPicker             bool   `json:"in_picker,omitempty"`
	RequiresAdvanced     bool   `json:"requires_advanced,omitempty"`
	SupportsThinking     bool   `json:"supports_thinking,omitempty"`
}

// UserStatusResult holds model picker and subscription tier info extracted from GetUserStatus.
type UserStatusResult struct {
	ModePickerTitle string           `json:"mode_picker_title,omitempty"`
	Tier            string           `json:"tier,omitempty"`
	Models          []BardModeOption `json:"models"`
	// FeatureGates lists feature gate IDs enabled for this account.
	FeatureGates []int32 `json:"-"`
}

// featureGateComputerUse is CAN_USE_JANUS_COMPUTER_USE (observed in Gemini.app 1.159.4.1815).
const featureGateComputerUse = 175

// ComputerUseGate reports whether Computer Use is enabled for this account.
// known is false when the server omitted the feature gate list.
func (r *UserStatusResult) ComputerUseGate() (open, known bool) {
	return slices.Contains(r.FeatureGates, featureGateComputerUse), len(r.FeatureGates) > 0
}

// EncodeGetUserStatusRequest encodes a request to fetch account status and available models.
func EncodeGetUserStatusRequest(metadata []byte) []byte {
	b := NewBuilder()
	b.AppendMessage(1, metadata)
	return b.Bytes()
}

type pickerCategory struct {
	modeIDs          []string
	requiresAdvanced bool
}

// DecodeGetUserStatusResponse decodes the model list and picker configuration from GetUserStatus.
func DecodeGetUserStatusResponse(data []byte) (*UserStatusResult, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, err
	}
	res := &UserStatusResult{
		Models: []BardModeOption{},
	}
	byID := map[string]BardModeOption{}
	var rawOrder []string
	var categories []pickerCategory
	var tierCode uint64
	hasUltraPolicy := false
	hasAdvanced := false

	for _, f := range fields {
		switch f.Num {
		case 17: // repeated RobinBardModeConfig
			if f.WireType != WireBytes {
				continue
			}
			m := decodeBardModeConfig(f.Bytes)
			if m.ID != "" {
				if _, exists := byID[m.ID]; !exists {
					rawOrder = append(rawOrder, m.ID)
				}
				byID[m.ID] = m
			}
		case 18: // repeated BardModePickerCategory
			if f.WireType != WireBytes {
				continue
			}
			cat := decodePickerCategory(f.Bytes)
			if cat.requiresAdvanced {
				hasAdvanced = true
			}
			categories = append(categories, cat)
		case 21:
			if f.WireType == WireVarint {
				tierCode = f.Varint
			}
		case 27: // mode_picker_title
			if f.WireType == WireBytes {
				res.ModePickerTitle = string(f.Bytes)
			}
		case 34:
			if f.WireType == WireBytes && strings.Contains(strings.ToLower(string(f.Bytes)), "ultra") {
				hasUltraPolicy = true
			}
		case 19: // repeated FeatureGate (packed or individual varint); field 36 is a hash string.
			if f.WireType == WireVarint {
				res.FeatureGates = append(res.FeatureGates, int32(f.Varint))
				continue
			}
			for rest := f.Bytes; len(rest) > 0; {
				v, n := binary.Uvarint(rest)
				if n <= 0 {
					break
				}
				res.FeatureGates = append(res.FeatureGates, int32(v))
				rest = rest[n:]
			}
		}
	}

	if hasUltraPolicy || tierCode >= 5 {
		res.Tier = "Ultra"
	} else if hasAdvanced || tierCode >= 2 {
		res.Tier = "Pro"
	}

	seen := map[string]bool{}
	for _, cat := range categories {
		for _, id := range cat.modeIDs {
			m, ok := byID[id]
			if !ok || seen[id] {
				continue
			}
			m.InPicker = true
			m.RequiresAdvanced = cat.requiresAdvanced
			res.Models = append(res.Models, m)
			seen[id] = true
		}
	}
	for _, id := range rawOrder {
		if seen[id] {
			continue
		}
		res.Models = append(res.Models, byID[id])
	}
	return res, nil
}

// BotSummary is a summary of a Gem (custom/preset bot) in the user account.
type BotSummary struct {
	ID          string   `json:"id"`
	Name        string   `json:"name"`
	Description string   `json:"description,omitempty"`
	Starters    []string `json:"starters,omitempty"`
	IsCustom    bool     `json:"is_custom,omitempty"`
}

// EncodeListBotsRequest encodes a request to list Gems (bots).
func EncodeListBotsRequest(metadata []byte) []byte {
	b := NewBuilder()
	b.AppendMessage(1, metadata)
	return b.Bytes()
}
