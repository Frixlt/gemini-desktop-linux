package proto

import (
	"strings"
)

// VegaTaskActionParams holds parameters for ApplyVegaTaskAction.
type VegaTaskActionParams struct {
	ClientActionID   string `json:"client_action_id,omitempty"`
	TaskID           string `json:"task_id,omitempty"`
	RunID            string `json:"run_id,omitempty"`
	ExpectedRevision int64  `json:"expected_revision,omitempty"`
	// Action: "pause", "resume", "run_now", "delete", "stop_run", "retry_run", "steer_run", "respond_to_input"
	Action           string `json:"action"`
	SteerMessage     string `json:"steer_message,omitempty"`
	InputID          string `json:"input_id,omitempty"`
	SelectedOptionID string `json:"selected_option_id,omitempty"`
	FreeText         string `json:"free_text,omitempty"`
	Confirmed        bool   `json:"confirmed,omitempty"`
	PendingHash      string `json:"pending_hash,omitempty"`
}

// VegaTaskActionResult holds the decoded ApplyVegaTaskAction response.
type VegaTaskActionResult struct {
	ClientActionID string       `json:"client_action_id,omitempty"`
	Code           int32        `json:"code,omitempty"`
	Message        string       `json:"message,omitempty"`
	Task           *VegaTask    `json:"task,omitempty"`
	Run            *VegaTaskRun `json:"run,omitempty"`
}

// EncodeListVegaTasksRequest encodes ListVegaTasksRequest.
//
//	1: bool scheduled_only
//	2: int32 page_size
//	3: string page_token
//	100: RequestMetadata request_metadata
func EncodeListVegaTasksRequest(metadata []byte, scheduledOnly bool, pageSize int32, pageToken string) []byte {
	b := NewBuilder()
	if scheduledOnly {
		b.AppendBool(1, true)
	}
	if pageSize <= 0 {
		pageSize = 30
	}
	b.AppendInt32(2, pageSize)
	if pt := strings.TrimSpace(pageToken); pt != "" {
		b.AppendString(3, pt)
	}
	if len(metadata) > 0 {
		b.AppendMessage(100, metadata)
	}
	return b.Bytes()
}

// DecodeListVegaTasksResponse decodes ListVegaTasksResponse.
func DecodeListVegaTasksResponse(data []byte) (*ListVegaTasksResult, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, err
	}
	res := &ListVegaTasksResult{Tasks: []VegaTask{}}
	for _, f := range fields {
		switch f.Num {
		case 1:
			if f.WireType == WireBytes {
				if t, ok := decodeVegaTask(f.Bytes); ok {
					res.Tasks = append(res.Tasks, t)
				}
			}
		case 2:
			if f.WireType == WireBytes {
				res.NextPageToken = strings.TrimSpace(string(f.Bytes))
			}
		case 3:
			if f.WireType == WireVarint {
				res.TotalSize = int32(f.Varint)
			}
		}
	}
	return res, nil
}

// EncodeGetVegaTaskRequest encodes GetVegaTaskRequest.
func EncodeGetVegaTaskRequest(metadata []byte, taskID string) []byte {
	b := NewBuilder()
	b.AppendString(1, strings.TrimSpace(taskID))
	if len(metadata) > 0 {
		b.AppendMessage(100, metadata)
	}
	return b.Bytes()
}

// DecodeGetVegaTaskResponse decodes GetVegaTaskResponse.
func DecodeGetVegaTaskResponse(data []byte) (*VegaTask, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, err
	}
	for _, f := range fields {
		if f.Num == 1 && f.WireType == WireBytes {
			if t, ok := decodeVegaTask(f.Bytes); ok {
				return &t, nil
			}
		}
	}
	return nil, nil
}

// EncodeListVegaTaskRunsRequest encodes ListVegaTaskRunsRequest.
//
//	1: string task_id
//	3: int32 page_size
//	4: string page_token
//	6: bool group_by_task
//	100: RequestMetadata request_metadata
func EncodeListVegaTaskRunsRequest(metadata []byte, taskID string, pageSize int32, pageToken string, groupByTask bool) []byte {
	b := NewBuilder()
	if tid := strings.TrimSpace(taskID); tid != "" {
		b.AppendString(1, tid)
	}
	if pageSize <= 0 {
		pageSize = 30
	}
	b.AppendInt32(3, pageSize)
	if pt := strings.TrimSpace(pageToken); pt != "" {
		b.AppendString(4, pt)
	}
	if groupByTask {
		b.AppendBool(6, true)
	}
	if len(metadata) > 0 {
		b.AppendMessage(100, metadata)
	}
	return b.Bytes()
}

// DecodeListVegaTaskRunsResponse decodes ListVegaTaskRunsResponse.
func DecodeListVegaTaskRunsResponse(data []byte) (*ListVegaTaskRunsResult, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, err
	}
	res := &ListVegaTaskRunsResult{Runs: []VegaTaskRun{}}
	for _, f := range fields {
		switch f.Num {
		case 1:
			if f.WireType == WireBytes {
				if r, ok := decodeVegaTaskRun(f.Bytes); ok {
					res.Runs = append(res.Runs, r)
				}
			}
		case 2:
			if f.WireType == WireBytes {
				res.NextPageToken = strings.TrimSpace(string(f.Bytes))
			}
		}
	}
	return res, nil
}

// EncodeGetVegaTaskRunRequest encodes GetVegaTaskRunRequest.
func EncodeGetVegaTaskRunRequest(metadata []byte, runID string) []byte {
	b := NewBuilder()
	b.AppendString(1, strings.TrimSpace(runID))
	if len(metadata) > 0 {
		b.AppendMessage(100, metadata)
	}
	return b.Bytes()
}

// DecodeGetVegaTaskRunResponse decodes GetVegaTaskRunResponse.
func DecodeGetVegaTaskRunResponse(data []byte) (*VegaTaskRun, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, err
	}
	for _, f := range fields {
		if f.Num == 1 && f.WireType == WireBytes {
			if r, ok := decodeVegaTaskRun(f.Bytes); ok {
				return &r, nil
			}
		}
	}
	return nil, nil
}

// EncodeApplyVegaTaskActionRequest encodes ApplyVegaTaskActionRequest.
func EncodeApplyVegaTaskActionRequest(metadata []byte, p VegaTaskActionParams) []byte {
	act := NewBuilder()
	if cid := strings.TrimSpace(p.ClientActionID); cid != "" {
		act.AppendString(1, cid)
	}
	if tid := strings.TrimSpace(p.TaskID); tid != "" {
		act.AppendString(2, tid)
	}
	if rid := strings.TrimSpace(p.RunID); rid != "" {
		act.AppendString(3, rid)
	}
	if p.ExpectedRevision > 0 {
		act.AppendInt64(4, p.ExpectedRevision)
	}
	switch strings.ToLower(strings.TrimSpace(p.Action)) {
	case "pause":
		act.AppendInt32(6, VegaTaskControlPause)
	case "resume":
		act.AppendInt32(6, VegaTaskControlResume)
	case "run_now":
		act.AppendInt32(6, VegaTaskControlRunNow)
	case "delete":
		act.AppendInt32(6, VegaTaskControlDelete)
	case "stop", "stop_run":
		act.AppendInt32(7, VegaRunControlStop)
	case "retry", "retry_run":
		act.AppendInt32(7, VegaRunControlRetry)
	case "respond_to_input", "respond":
		ans := NewBuilder()
		if p.InputID != "" {
			ans.AppendString(1, p.InputID)
		}
		if p.SelectedOptionID != "" {
			ans.AppendString(2, p.SelectedOptionID)
		}
		if p.FreeText != "" {
			ans.AppendString(3, p.FreeText)
		}
		if p.Confirmed {
			ans.AppendBool(4, true)
		}
		if p.PendingHash != "" {
			ans.AppendString(5, p.PendingHash)
		}
		act.AppendMessage(8, ans.Bytes())
	case "steer", "steer_run":
		st := NewBuilder()
		if msg := strings.TrimSpace(p.SteerMessage); msg != "" {
			st.AppendString(1, msg)
		}
		act.AppendMessage(9, st.Bytes())
	}

	b := NewBuilder()
	b.AppendMessage(1, act.Bytes())
	if len(metadata) > 0 {
		b.AppendMessage(100, metadata)
	}
	return b.Bytes()
}

// DecodeApplyVegaTaskActionResponse decodes ApplyVegaTaskActionResponse.
func DecodeApplyVegaTaskActionResponse(data []byte) (*VegaTaskActionResult, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, err
	}
	res := &VegaTaskActionResult{}
	for _, f := range fields {
		switch f.Num {
		case 1:
			if f.WireType == WireBytes {
				res.ClientActionID = strings.TrimSpace(string(f.Bytes))
			}
		case 2:
			if f.WireType == WireVarint {
				res.Code = int32(f.Varint)
			}
		case 3:
			if f.WireType == WireBytes {
				res.Message = strings.TrimSpace(string(f.Bytes))
			}
		case 4: // VegaTaskUpdate (1: task, 2: run)
			if f.WireType == WireBytes {
				uf, _ := ParseFields(f.Bytes)
				for _, u := range uf {
					if u.WireType != WireBytes {
						continue
					}
					switch u.Num {
					case 1:
						if t, ok := decodeVegaTask(u.Bytes); ok {
							res.Task = &t
						}
					case 2:
						if r, ok := decodeVegaTaskRun(u.Bytes); ok {
							res.Run = &r
						}
					}
				}
			}
		}
	}
	return res, nil
}

func decodeVegaTask(data []byte) (VegaTask, bool) {
	fields, err := ParseFields(data)
	if err != nil {
		return VegaTask{}, false
	}
	var t VegaTask
	for _, f := range fields {
		switch f.Num {
		case 1:
			if f.WireType == WireBytes {
				t.TaskID = strings.TrimSpace(string(f.Bytes))
			}
		case 2:
			if f.WireType == WireVarint {
				t.Revision = int64(f.Varint)
			}
		case 3:
			if f.WireType == WireBytes {
				t.Title = strings.TrimSpace(string(f.Bytes))
			}
		case 4:
			if f.WireType == WireBytes {
				t.Description = strings.TrimSpace(string(f.Bytes))
			}
		case 5:
			if f.WireType == WireVarint {
				t.Status = int32(f.Varint)
			}
		case 6: // VegaTaskSchedule (11: summary)
			if f.WireType == WireBytes {
				sf, _ := ParseFields(f.Bytes)
				for _, s := range sf {
					if s.Num == 11 && s.WireType == WireBytes {
						t.ScheduleSummary = strings.TrimSpace(string(s.Bytes))
					}
				}
			}
		case 7:
			if f.WireType == WireBytes {
				t.NextRunUnix = decodeTimestampSeconds(f.Bytes)
			}
		case 8:
			if f.WireType == WireBytes {
				t.CreatedUnix = decodeTimestampSeconds(f.Bytes)
			}
		case 9:
			if f.WireType == WireBytes {
				t.UpdatedUnix = decodeTimestampSeconds(f.Bytes)
			}
		case 14:
			if f.WireType == WireVarint {
				t.PrimaryKind = int32(f.Varint)
			}
		case 101:
			if f.WireType == WireBytes {
				t.ConversationID = strings.TrimSpace(string(f.Bytes))
			}
		case 102:
			if f.WireType == WireVarint {
				t.SupportsRunNow = f.Varint != 0
			}
		case 103:
			if f.WireType == WireVarint {
				t.Source = int32(f.Varint)
			}
		}
	}
	t.StatusLabel = VegaTaskStatusLabel(t.Status)
	if t.TaskID == "" && t.Title == "" {
		return VegaTask{}, false
	}
	return t, true
}
