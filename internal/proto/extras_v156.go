package proto

import (
	"strings"
)

// MonothreadTopicCluster holds topic cluster range metadata inside a continuous Monothread conversation.
type MonothreadTopicCluster struct {
	ClusterID      string `json:"cluster_id"`
	Label          string `json:"label"`
	StartRequestID string `json:"start_request_id,omitempty"`
	EndRequestID   string `json:"end_request_id,omitempty"`
	TurnCount      int32  `json:"turn_count,omitempty"`
	StartUnix      int64  `json:"start_unix,omitempty"`
	EndUnix        int64  `json:"end_unix,omitempty"`
	LabelSource    int32  `json:"label_source,omitempty"`
}

// MonothreadTosConsentCard holds first-time Terms of Service consent card info for agent mode.
type MonothreadTosConsentCard struct {
	TosVersionNo        int64  `json:"tos_version_no,omitempty"`
	HeaderText          string `json:"header_text,omitempty"`
	BulletMarkdown      string `json:"bullet_markdown,omitempty"`
	FooterMarkdown      string `json:"footer_markdown,omitempty"`
	ContinueLabel       string `json:"continue_label,omitempty"`
	DeclineLabel        string `json:"decline_label,omitempty"`
	AcceptedReceiptText string `json:"accepted_receipt_text,omitempty"`
}

// MonothreadConnectAppsCard holds the Google Workspace app connection card info for agents.
type MonothreadConnectAppsCard struct {
	HeaderText           string `json:"header_text,omitempty"`
	BodyText             string `json:"body_text,omitempty"`
	FooterMarkdown       string `json:"footer_markdown,omitempty"`
	ConnectLabel         string `json:"connect_label,omitempty"`
	DeclineLabel         string `json:"decline_label,omitempty"`
	ConnectedReceiptText string `json:"connected_receipt_text,omitempty"`
}

// MonothreadConversation holds the decoded GetMonothreadConversation response.
type MonothreadConversation struct {
	ConversationID      string                     `json:"conversation_id"`
	Turns               []ConversationTurn         `json:"turns"`
	OlderPageToken      string                     `json:"older_page_token,omitempty"`
	InFlightRequestID   string                     `json:"in_flight_request_id,omitempty"`
	ActiveInteractionID string                     `json:"active_interaction_id,omitempty"`
	TosConsentCard      *MonothreadTosConsentCard  `json:"tos_consent_card,omitempty"`
	ConnectAppsCard     *MonothreadConnectAppsCard `json:"connect_apps_card,omitempty"`
	TopicClusters       []MonothreadTopicCluster   `json:"topic_clusters,omitempty"`
}

// EncodeGetMonothreadConversationRequest encodes GetMonothreadConversationRequest.
//
//	1: string conversation_id
//	2: int32 page_size
//	3: string page_token
//	4: RequestMetadata metadata
//	9: bool include_turn_previews
//	10: bool include_topic_clusters
func EncodeGetMonothreadConversationRequest(metadata []byte, conversationID string, pageSize int32, pageToken string, includeTopicClusters bool) []byte {
	b := NewBuilder()
	if id := strings.TrimSpace(conversationID); id != "" {
		b.AppendString(1, id)
	}
	if pageSize <= 0 {
		pageSize = 30
	}
	b.AppendInt32(2, pageSize)
	if pt := strings.TrimSpace(pageToken); pt != "" {
		b.AppendString(3, pt)
	}
	if len(metadata) > 0 {
		b.AppendMessage(4, metadata)
	}
	if includeTopicClusters {
		b.AppendBool(10, true)
	}
	return b.Bytes()
}

// DecodeGetMonothreadConversationResponse decodes GetMonothreadConversationResponse.
func DecodeGetMonothreadConversationResponse(data []byte) (*MonothreadConversation, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, err
	}
	res := &MonothreadConversation{
		Turns:         []ConversationTurn{},
		TopicClusters: []MonothreadTopicCluster{},
	}
	for _, f := range fields {
		switch f.Num {
		case 1:
			if f.WireType == WireBytes {
				res.ConversationID = strings.TrimSpace(string(f.Bytes))
			}
		case 2:
			if f.WireType == WireBytes {
				if turn, terr := decodeConversationTurn(f.Bytes); terr == nil {
					res.Turns = append(res.Turns, turn)
				}
			}
		case 3:
			if f.WireType == WireBytes {
				res.OlderPageToken = strings.TrimSpace(string(f.Bytes))
			}
		case 4:
			if f.WireType == WireBytes {
				res.InFlightRequestID = strings.TrimSpace(string(f.Bytes))
			}
		case 5:
			if f.WireType == WireBytes {
				res.ActiveInteractionID = strings.TrimSpace(string(f.Bytes))
			}
		case 9:
			if f.WireType == WireBytes {
				if card := decodeMonothreadTosConsentCard(f.Bytes); card != nil {
					res.TosConsentCard = card
				}
			}
		case 10:
			if f.WireType == WireBytes {
				if card := decodeMonothreadConnectAppsCard(f.Bytes); card != nil {
					res.ConnectAppsCard = card
				}
			}
		case 13:
			if f.WireType == WireBytes {
				if cl, ok := decodeMonothreadTopicCluster(f.Bytes); ok {
					res.TopicClusters = append(res.TopicClusters, cl)
				}
			}
		}
	}
	return res, nil
}

func decodeMonothreadTosConsentCard(data []byte) *MonothreadTosConsentCard {
	fields, err := ParseFields(data)
	if err != nil {
		return nil
	}
	var c MonothreadTosConsentCard
	for _, f := range fields {
		switch f.Num {
		case 1:
			if f.WireType == WireVarint {
				c.TosVersionNo = int64(f.Varint)
			}
		case 2:
			if f.WireType == WireBytes {
				c.HeaderText = strings.TrimSpace(string(f.Bytes))
			}
		case 3:
			if f.WireType == WireBytes {
				c.BulletMarkdown = strings.TrimSpace(string(f.Bytes))
			}
		case 4:
			if f.WireType == WireBytes {
				c.FooterMarkdown = strings.TrimSpace(string(f.Bytes))
			}
		case 5:
			if f.WireType == WireBytes {
				c.ContinueLabel = strings.TrimSpace(string(f.Bytes))
			}
		case 6:
			if f.WireType == WireBytes {
				c.DeclineLabel = strings.TrimSpace(string(f.Bytes))
			}
		case 7:
			if f.WireType == WireBytes {
				c.AcceptedReceiptText = strings.TrimSpace(string(f.Bytes))
			}
		}
	}
	if c.HeaderText == "" && c.BulletMarkdown == "" && c.TosVersionNo == 0 {
		return nil
	}
	return &c
}

func decodeMonothreadConnectAppsCard(data []byte) *MonothreadConnectAppsCard {
	fields, err := ParseFields(data)
	if err != nil {
		return nil
	}
	var c MonothreadConnectAppsCard
	for _, f := range fields {
		if f.WireType != WireBytes {
			continue
		}
		switch f.Num {
		case 2:
			c.HeaderText = strings.TrimSpace(string(f.Bytes))
		case 3:
			c.BodyText = strings.TrimSpace(string(f.Bytes))
		case 4:
			c.FooterMarkdown = strings.TrimSpace(string(f.Bytes))
		case 5:
			c.ConnectLabel = strings.TrimSpace(string(f.Bytes))
		case 6:
			c.DeclineLabel = strings.TrimSpace(string(f.Bytes))
		case 7:
			c.ConnectedReceiptText = strings.TrimSpace(string(f.Bytes))
		}
	}
	if c.HeaderText == "" && c.BodyText == "" {
		return nil
	}
	return &c
}

func decodeMonothreadTopicCluster(data []byte) (MonothreadTopicCluster, bool) {
	fields, err := ParseFields(data)
	if err != nil {
		return MonothreadTopicCluster{}, false
	}
	var cl MonothreadTopicCluster
	for _, f := range fields {
		switch f.Num {
		case 1:
			if f.WireType == WireBytes {
				cl.ClusterID = strings.TrimSpace(string(f.Bytes))
			}
		case 2:
			if f.WireType == WireBytes {
				cl.Label = strings.TrimSpace(string(f.Bytes))
			}
		case 3:
			if f.WireType == WireBytes {
				cl.StartRequestID = strings.TrimSpace(string(f.Bytes))
			}
		case 4:
			if f.WireType == WireBytes {
				cl.EndRequestID = strings.TrimSpace(string(f.Bytes))
			}
		case 5:
			if f.WireType == WireVarint {
				cl.TurnCount = int32(f.Varint)
			}
		case 6:
			if f.WireType == WireBytes {
				cl.StartUnix = decodeTimestampSeconds(f.Bytes)
			}
		case 7:
			if f.WireType == WireBytes {
				cl.EndUnix = decodeTimestampSeconds(f.Bytes)
			}
		case 8:
			if f.WireType == WireVarint {
				cl.LabelSource = int32(f.Varint)
			}
		}
	}
	if cl.ClusterID == "" && cl.Label == "" {
		return MonothreadTopicCluster{}, false
	}
	return cl, true
}

// VegaTaskStatus enum (VegaTask.Status)
const (
	VegaTaskStatusUnspecified int32 = 0
	VegaTaskStatusActive      int32 = 1
	VegaTaskStatusPaused      int32 = 2
	VegaTaskStatusCompleted   int32 = 3
)

// VegaTaskRunState enum (VegaTaskRunState)
const (
	VegaRunStateUnspecified int32 = 0
	VegaRunStateQueued      int32 = 1
	VegaRunStateRunning     int32 = 2
	VegaRunStateNeedsInput  int32 = 3
	VegaRunStateCompleted   int32 = 4
	VegaRunStateFailed      int32 = 5
	VegaRunStateStopped     int32 = 6
)

// VegaTaskControl enum (VegaTaskControl)
const (
	VegaTaskControlUnspecified int32 = 0
	VegaTaskControlPause       int32 = 1
	VegaTaskControlResume      int32 = 2
	VegaTaskControlRunNow      int32 = 3
	VegaTaskControlDelete      int32 = 4
)

// VegaRunControl enum (VegaRunControl)
const (
	VegaRunControlUnspecified int32 = 0
	VegaRunControlStop        int32 = 1
	VegaRunControlRetry       int32 = 2 // added in 1.159
)

// VegaTaskStatusLabel converts a VegaTask.status code to a display string.
func VegaTaskStatusLabel(s int32) string {
	switch s {
	case VegaTaskStatusActive:
		return "active"
	case VegaTaskStatusPaused:
		return "paused"
	case VegaTaskStatusCompleted:
		return "completed"
	default:
		return "unspecified"
	}
}

// VegaRunStateLabel converts a VegaTaskRunState code to a display string.
func VegaRunStateLabel(s int32) string {
	switch s {
	case VegaRunStateQueued:
		return "queued"
	case VegaRunStateRunning:
		return "running"
	case VegaRunStateNeedsInput:
		return "needs_input"
	case VegaRunStateCompleted:
		return "completed"
	case VegaRunStateFailed:
		return "failed"
	case VegaRunStateStopped:
		return "stopped"
	default:
		return "unspecified"
	}
}

// VegaStepStateLabel converts a VegaTrajectoryStep.StepState code to a display string.
func VegaStepStateLabel(s int32) string {
	switch s {
	case 1:
		return "in_progress"
	case 2:
		return "done"
	case 3:
		return "waiting_for_input"
	case 4:
		return "failed"
	default:
		return "unspecified"
	}
}

// VegaTask defines a background agent task (one-time or recurring).
type VegaTask struct {
	TaskID          string `json:"task_id"`
	Revision        int64  `json:"revision,omitempty"`
	Title           string `json:"title"`
	Description     string `json:"description,omitempty"`
	Status          int32  `json:"status,omitempty"`
	StatusLabel     string `json:"status_label,omitempty"`
	ScheduleSummary string `json:"schedule_summary,omitempty"`
	NextRunUnix     int64  `json:"next_run_unix,omitempty"`
	CreatedUnix     int64  `json:"created_unix,omitempty"`
	UpdatedUnix     int64  `json:"updated_unix,omitempty"`
	PrimaryKind     int32  `json:"primary_kind,omitempty"`
	ConversationID  string `json:"conversation_id,omitempty"`
	SupportsRunNow  bool   `json:"supports_run_now,omitempty"`
	Source          int32  `json:"source,omitempty"`
}

// VegaChoiceOption represents a choice option in VegaPendingInput.
type VegaChoiceOption struct {
	OptionID string `json:"option_id"`
	Label    string `json:"label"`
	Subtitle string `json:"subtitle,omitempty"`
}

// VegaPendingInput represents an agent input request waiting for user confirmation/selection.
type VegaPendingInput struct {
	InputID         string             `json:"input_id"`
	ActionChipLabel string             `json:"action_chip_label,omitempty"`
	Prompt          string             `json:"prompt,omitempty"`
	Options         []VegaChoiceOption `json:"options,omitempty"`
	AllowFreeText   bool               `json:"allow_free_text,omitempty"`
	ReviewHeading   string             `json:"review_heading,omitempty"`
	ConfirmLabel    string             `json:"confirm_label,omitempty"`
	PendingHash     string             `json:"pending_hash,omitempty"`
}

// VegaTrajectoryStep represents a single agent execution trajectory step.
type VegaTrajectoryStep struct {
	State             int32  `json:"state,omitempty"`
	StateLabel        string `json:"state_label,omitempty"`
	TimestampUnix     int64  `json:"timestamp_unix,omitempty"`
	Text              string `json:"text,omitempty"`
	Kind              int32  `json:"kind,omitempty"`
	Detail            string `json:"detail,omitempty"`
	NarrationMarkdown string `json:"narration_markdown,omitempty"`
	IconHint          string `json:"icon_hint,omitempty"`
}

// VegaTaskRun represents a single execution instance of an agent task.
type VegaTaskRun struct {
	RunID                string               `json:"run_id"`
	TaskID               string               `json:"task_id,omitempty"`
	Revision             int64                `json:"revision,omitempty"`
	Title                string               `json:"title"`
	Recurring            bool                 `json:"recurring,omitempty"`
	State                int32                `json:"state,omitempty"`
	StateLabel           string               `json:"state_label,omitempty"`
	ActivityKind         int32                `json:"activity_kind,omitempty"`
	ActivityText         string               `json:"activity_text,omitempty"`
	Summary              string               `json:"summary,omitempty"`
	PendingInput         *VegaPendingInput    `json:"pending_input,omitempty"`
	CreatedUnix          int64                `json:"created_unix,omitempty"`
	StartedUnix          int64                `json:"started_unix,omitempty"`
	EndedUnix            int64                `json:"ended_unix,omitempty"`
	UpdatedUnix          int64                `json:"updated_unix,omitempty"`
	Steps                []VegaTrajectoryStep `json:"steps,omitempty"`
	PrimaryKind          int32                `json:"primary_kind,omitempty"`
	ConversationID       string               `json:"conversation_id,omitempty"`
	SourceConversationID string               `json:"source_conversation_id,omitempty"`
	Source               int32                `json:"source,omitempty"`
	CanRetry             bool                 `json:"can_retry,omitempty"` // added in 1.159
}

// ListVegaTasksResult holds the decoded ListVegaTasks response.
type ListVegaTasksResult struct {
	Tasks         []VegaTask `json:"tasks"`
	NextPageToken string     `json:"next_page_token,omitempty"`
	TotalSize     int32      `json:"total_size,omitempty"`
}

// ListVegaTaskRunsResult holds the decoded ListVegaTaskRuns response.
type ListVegaTaskRunsResult struct {
	Runs          []VegaTaskRun `json:"runs"`
	NextPageToken string        `json:"next_page_token,omitempty"`
}
