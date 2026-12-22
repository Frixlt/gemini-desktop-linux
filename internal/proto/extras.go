package proto

import (
	"fmt"
	"strings"
)

// RemoteNotebook represents a Gemini notebook stored on the server.
type RemoteNotebook struct {
	ID            string `json:"id"`
	Title         string `json:"title"`
	UpdatedAtUnix int64  `json:"updated_at_unix"`
	SourceCount   int    `json:"source_count"`
}

// EncodeListGeminiNotebooksRequest encodes a request to list server notebooks.
func EncodeListGeminiNotebooksRequest(metadata []byte) []byte {
	b := NewBuilder()
	b.AppendMessage(1, metadata)
	return b.Bytes()
}

// DecodeListGeminiNotebooksResponse decodes a list-notebooks response from the server.
func DecodeListGeminiNotebooksResponse(data []byte) ([]RemoteNotebook, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, err
	}
	out := []RemoteNotebook{}
	for _, f := range fields {
		if f.Num != 1 || f.WireType != WireBytes {
			continue
		}
		nf, err := ParseFields(f.Bytes)
		if err != nil {
			continue
		}
		var nb RemoteNotebook
		for _, sf := range nf {
			switch sf.Num {
			case 1:
				if sf.WireType == WireBytes {
					nb.ID = string(sf.Bytes)
				}
			case 2:
				if sf.WireType == WireBytes {
					nb.Title = strings.TrimSpace(string(sf.Bytes))
				}
			case 3:
				if sf.WireType == WireBytes {
					nb.UpdatedAtUnix = decodeTimestampSeconds(sf.Bytes)
				}
			case 4:
				if sf.WireType == WireVarint {
					nb.SourceCount = int(sf.Varint)
				}
			}
		}
		if nb.ID != "" {
			if nb.Title == "" {
				nb.Title = "Untitled notebook"
			}
			out = append(out, nb)
		}
	}
	return out, nil
}

// EncodeCreateGbhNotebookRequest encodes a request to create a server notebook.
func EncodeCreateGbhNotebookRequest(metadata []byte, title string) []byte {
	b := NewBuilder()
	b.AppendMessage(1, metadata)
	b.AppendString(2, strings.TrimSpace(title))
	return b.Bytes()
}

// DecodeCreateGbhNotebookResponse decodes the created notebook from a create-notebook response.
func DecodeCreateGbhNotebookResponse(data []byte) (*RemoteNotebook, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, err
	}
	nb := &RemoteNotebook{}
	for _, f := range fields {
		switch f.Num {
		case 1:
			if f.WireType == WireBytes {
				s := string(f.Bytes)
				if strings.HasPrefix(s, "notebooks/") {
					nb.ID = s
				} else {
					sub, _ := ParseFields(f.Bytes)
					for _, sf := range sub {
						switch sf.Num {
						case 1:
							if sf.WireType == WireBytes {
								nb.ID = string(sf.Bytes)
							}
						case 2:
							if sf.WireType == WireBytes {
								nb.Title = string(sf.Bytes)
							}
						}
					}
				}
			}
		case 2:
			if f.WireType == WireBytes && nb.Title == "" {
				nb.Title = string(f.Bytes)
			}
		}
	}
	if nb.ID == "" {
		return nil, fmt.Errorf("created notebook ID not found in response")
	}
	return nb, nil
}

// RemoteSchedule represents a Gemini scheduled task (RemySchedule) registered on the server.
type RemoteSchedule struct {
	ID                 string `json:"id"`
	Title              string `json:"title"`
	Prompt             string `json:"prompt"`
	ScheduleType       string `json:"schedule_type"`
	TimeOfDay          string `json:"time_of_day"`
	ScheduleDesc       string `json:"schedule_desc,omitempty"`
	TimeZone           string `json:"time_zone,omitempty"`
	Enabled            bool   `json:"enabled"`
	LastRunUnix        int64  `json:"last_run_unix,omitempty"`
	LastConversationID string `json:"last_conversation_id,omitempty"`
}

// RecommendedSchedule represents a recommended scheduled task template suggested by the server.
type RecommendedSchedule struct {
	ID          string `json:"id"`
	Title       string `json:"title"`
	Description string `json:"description,omitempty"`
	Prompt      string `json:"prompt,omitempty"`
}

// EncodeListRemySchedulesRequest encodes a request to list server scheduled tasks.
func EncodeListRemySchedulesRequest(metadata []byte) []byte {
	b := NewBuilder()
	b.AppendMessage(1, metadata)
	return b.Bytes()
}

// DecodeListRemySchedulesResponse decodes a list-scheduled-tasks response from the server.
func DecodeListRemySchedulesResponse(data []byte) ([]RemoteSchedule, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, err
	}
	out := []RemoteSchedule{}
	for _, f := range fields {
		if f.Num != 1 || f.WireType != WireBytes {
			continue
		}
		sf, err := ParseFields(f.Bytes)
		if err != nil {
			continue
		}
		item := RemoteSchedule{
			ScheduleType: "daily",
			TimeOfDay:    "09:00",
			Enabled:      true,
		}
		hasExplicitEnabled := false
		var stateVal uint64
		for _, sub := range sf {
			switch sub.Num {
			case 1:
				if sub.WireType == WireBytes {
					item.ID = string(sub.Bytes)
				}
			case 2:
				if sub.WireType == WireBytes {
					item.Title = strings.TrimSpace(string(sub.Bytes))
				}
			case 3:
				if sub.WireType == WireVarint {
					stateVal = sub.Varint
				}
			case 4: // daily schedule: f1 -> {f1: hour, f2: minute}
				item.ScheduleType = "daily"
				if h, m, ok := decodeScheduleHourMinute(sub.Bytes, 1); ok {
					item.TimeOfDay = fmt.Sprintf("%02d:%02d", h, m)
				}
			case 5: // weekly schedule: f2 -> {f1: hour, f2: minute}
				item.ScheduleType = "weekly"
				if h, m, ok := decodeScheduleHourMinute(sub.Bytes, 2); ok {
					item.TimeOfDay = fmt.Sprintf("%02d:%02d", h, m)
				}
			case 9:
				if sub.WireType == WireBytes {
					item.TimeZone = string(sub.Bytes)
				}
			case 10:
				if sub.WireType == WireBytes {
					item.Prompt = strings.TrimSpace(string(sub.Bytes))
				}
			case 12:
				if sub.WireType == WireVarint {
					hasExplicitEnabled = true
					item.Enabled = sub.Varint != 0
				}
			case 13:
				if sub.WireType == WireBytes {
					item.LastConversationID = string(sub.Bytes)
				}
			case 23:
				if sub.WireType == WireBytes {
					item.LastRunUnix = decodeTimestampSeconds(sub.Bytes)
				}
			case 25:
				if sub.WireType == WireBytes {
					item.ScheduleDesc = strings.TrimSpace(string(sub.Bytes))
				}
			}
		}
		if !hasExplicitEnabled && stateVal != 0 {
			item.Enabled = stateVal == 1
		}
		if item.ID != "" {
			if item.Title == "" {
				item.Title = "Scheduled task"
			}
			out = append(out, item)
		}
	}
	return out, nil
}

func decodeScheduleHourMinute(data []byte, timeField uint32) (int, int, bool) {
	fields, err := ParseFields(data)
	if err != nil {
		return 0, 0, false
	}
	for _, f := range fields {
		if f.Num == timeField && f.WireType == WireBytes {
			tf, err := ParseFields(f.Bytes)
			if err != nil {
				continue
			}
			var h, m int
			var found bool
			for _, sub := range tf {
				if sub.WireType != WireVarint {
					continue
				}
				switch sub.Num {
				case 1:
					h = int(sub.Varint)
					found = true
				case 2:
					m = int(sub.Varint)
				}
			}
			if found {
				return h, m, true
			}
		}
	}
	return 0, 0, false
}

// EncodeListRecommendedSchedulesRequest encodes a request to list recommended scheduled tasks.
func EncodeListRecommendedSchedulesRequest(metadata []byte) []byte {
	b := NewBuilder()
	b.AppendMessage(1, metadata)
	return b.Bytes()
}

// DecodeListRecommendedSchedulesResponse decodes a list-recommended-schedules response from the server.
func DecodeListRecommendedSchedulesResponse(data []byte) ([]RecommendedSchedule, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, err
	}
	out := []RecommendedSchedule{}
	for _, f := range fields {
		if f.Num != 1 || f.WireType != WireBytes {
			continue
		}
		rf, err := ParseFields(f.Bytes)
		if err != nil {
			continue
		}
		var rec RecommendedSchedule
		for _, sub := range rf {
			switch sub.Num {
			case 1: // Schedule template
				if sub.WireType == WireBytes {
					sf, _ := ParseFields(sub.Bytes)
					for _, s := range sf {
						switch s.Num {
						case 1:
							if s.WireType == WireBytes {
								rec.ID = string(s.Bytes)
							}
						case 2:
							if s.WireType == WireBytes {
								rec.Title = strings.TrimSpace(string(s.Bytes))
							}
						case 10:
							if s.WireType == WireBytes && rec.Prompt == "" {
								rec.Prompt = strings.TrimSpace(string(s.Bytes))
							}
						}
					}
				}
			case 3:
				if sub.WireType == WireBytes {
					rec.Description = strings.TrimSpace(string(sub.Bytes))
				}
			case 4:
				if sub.WireType == WireBytes {
					rec.Prompt = strings.TrimSpace(string(sub.Bytes))
				}
			}
		}
		if rec.Title != "" || rec.ID != "" {
			if rec.ID == "" {
				rec.ID = rec.Title
			}
			out = append(out, rec)
		}
	}
	return out, nil
}

// EncodeDeleteRemyScheduleRequest encodes a request to delete a server scheduled task.
func EncodeDeleteRemyScheduleRequest(metadata []byte, scheduleID string) []byte {
	b := NewBuilder()
	b.AppendMessage(1, metadata)
	b.AppendString(2, scheduleID)
	return b.Bytes()
}

// EncodeExecuteRemyScheduleRequest encodes a request to run a server scheduled task immediately.
func EncodeExecuteRemyScheduleRequest(metadata []byte, scheduleID string) []byte {
	b := NewBuilder()
	b.AppendMessage(1, metadata)
	b.AppendString(2, scheduleID)
	return b.Bytes()
}

// EncodeAddRecommendedScheduleRequest encodes a request to add a recommended scheduled task.
func EncodeAddRecommendedScheduleRequest(metadata []byte, templateID string) []byte {
	b := NewBuilder()
	b.AppendMessage(1, metadata)
	b.AppendString(2, templateID)
	return b.Bytes()
}

// AppArtifact represents a single item in the server library (document, Canvas, or generated media).
type AppArtifact struct {
	ID             string `json:"id"`
	Kind           string `json:"kind"` // "document" or "image"
	Title          string `json:"title"`
	URL            string `json:"url,omitempty"`
	ContentPreview string `json:"content_preview,omitempty"`
	ConversationID string `json:"conversation_id,omitempty"`
	RequestID      string `json:"request_id,omitempty"`
	ResponseID     string `json:"response_id,omitempty"`
	CreatedAtUnix  int64  `json:"created_at_unix"`
}

// EncodeListGeminiAppArtifactsRequest encodes a request to list library artifacts (documents f3=meta / media f4=meta).
func EncodeListGeminiAppArtifactsRequest(metadata []byte, pageSize int32, isMedia bool) []byte {
	if pageSize <= 0 {
		pageSize = 24
	}
	b := NewBuilder()
	b.AppendInt32(1, pageSize)
	if isMedia {
		b.AppendMessage(4, metadata)
	} else {
		b.AppendMessage(3, metadata)
	}
	return b.Bytes()
}
