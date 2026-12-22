package proto

import (
	"strings"
)

// DecodeListBotsResponse decodes the list of Gems from a ListBots response.
func DecodeListBotsResponse(data []byte) ([]BotSummary, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, err
	}
	var bots []BotSummary
	for _, f := range fields {
		if f.Num != 2 || f.WireType != WireBytes {
			continue
		}
		bf, err := ParseFields(f.Bytes)
		if err != nil {
			continue
		}
		var bot BotSummary
		for _, sub := range bf {
			switch sub.Num {
			case 1:
				if sub.WireType == WireBytes {
					bot.ID = string(sub.Bytes)
				}
			case 2: // metadata
				if sub.WireType == WireBytes {
					mf, _ := ParseFields(sub.Bytes)
					for _, m := range mf {
						switch m.Num {
						case 1:
							if m.WireType == WireBytes {
								bot.Name = string(m.Bytes)
							}
						case 2:
							if m.WireType == WireBytes {
								bot.Description = string(m.Bytes)
							}
						case 4:
							if m.WireType == WireBytes && len(m.Bytes) > 0 {
								bot.Starters = append(bot.Starters, string(m.Bytes))
							}
						case 6:
							if m.WireType == WireVarint && m.Varint == 1 {
								bot.IsCustom = true
							}
						}
					}
				}
			case 4:
				if sub.WireType == WireVarint && sub.Varint == 1 {
					bot.IsCustom = true
				}
			}
		}
		if bot.ID != "" && bot.Name != "" {
			bots = append(bots, bot)
		}
	}
	return bots, nil
}

// SearchConversationHit represents a single server conversation history search result.
type SearchConversationHit struct {
	ConversationID string `json:"conversation_id"`
	Title          string `json:"title"`
	Snippet        string `json:"snippet,omitempty"`
	RequestID      string `json:"request_id,omitempty"`
}

// EncodeSearchConversationsRequest encodes a full-text conversation history search request.
func EncodeSearchConversationsRequest(metadata []byte, query string, pageSize int32) []byte {
	if pageSize <= 0 {
		pageSize = 20
	}
	b := NewBuilder()
	b.AppendString(1, query)
	b.AppendInt32(2, pageSize)
	b.AppendMessage(4, metadata)
	return b.Bytes()
}

// DecodeSearchConversationsResponse decodes a SearchConversationHistory response.
func DecodeSearchConversationsResponse(data []byte) ([]SearchConversationHit, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, err
	}
	var hits []SearchConversationHit
	for _, f := range fields {
		if f.Num != 1 || f.WireType != WireBytes {
			continue
		}
		hf, err := ParseFields(f.Bytes)
		if err != nil {
			continue
		}
		var hit SearchConversationHit
		for _, sub := range hf {
			switch sub.Num {
			case 1:
				if sub.WireType == WireBytes {
					cf, _ := ParseFields(sub.Bytes)
					for _, c := range cf {
						if c.Num == 1 && c.WireType == WireBytes {
							hit.ConversationID = string(c.Bytes)
						} else if c.Num == 2 && c.WireType == WireBytes {
							hit.Title = string(c.Bytes)
						}
					}
				}
			case 3:
				if sub.WireType == WireBytes {
					sf, _ := ParseFields(sub.Bytes)
					for _, s := range sf {
						if s.Num == 2 && s.WireType == WireBytes && hit.Snippet == "" {
							hit.Snippet = strings.TrimSpace(string(s.Bytes))
						} else if s.Num == 5 && s.WireType == WireBytes {
							hit.RequestID = string(s.Bytes)
						}
					}
				}
			}
		}
		if hit.ConversationID != "" {
			hits = append(hits, hit)
		}
	}
	return hits, nil
}

func decodeBardModeConfig(data []byte) BardModeOption {
	var m BardModeOption
	fields, _ := ParseFields(data)
	for _, f := range fields {
		switch f.Num {
		case 1:
			m.ID = string(f.Bytes)
		case 2:
			m.Title = string(f.Bytes)
		case 3:
			m.Description = string(f.Bytes)
		case 4:
			m.BardMode = int32(f.Varint)
		case 18:
			m.ModeName = string(f.Bytes)
		case 19:
			m.TitleForPicker = string(f.Bytes)
		case 20:
			m.DescriptionForPicker = string(f.Bytes)
		case 23:
			m.ModeCategory = int32(f.Varint)
		case 26:
			m.FullModeName = string(f.Bytes)
		}
	}
	// Regular models support thinking level selection except Auto mode (mode_category=6)
	m.SupportsThinking = m.ModeCategory != 6
	return m
}

func decodePickerCategory(data []byte) pickerCategory {
	var c pickerCategory
	fields, _ := ParseFields(data)
	for _, f := range fields {
		switch f.Num {
		case 1:
			if f.WireType == WireBytes {
				c.modeIDs = append(c.modeIDs, string(f.Bytes))
			}
		case 2:
			if f.WireType == WireVarint {
				c.requiresAdvanced = f.Varint != 0
			}
		}
	}
	return c
}
