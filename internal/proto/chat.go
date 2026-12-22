package proto

import (
	"regexp"
	"strings"
)

var (
	spanTagRe               = regexp.MustCompile(`\[span_\d+\]\((?:start|end)_span\)`)
	followUpTagRe           = regexp.MustCompile(`(?s)<FollowUp\b([^>]*?)/>`)
	elicitationsGroupRe     = regexp.MustCompile(`(?s)<ElicitationsGroup\b([^>]*)>(.*?)</ElicitationsGroup>`)
	elicitationItemRe       = regexp.MustCompile(`(?s)<Elicitation\b([^>]*?)/>`)
	xmlAttrRe               = regexp.MustCompile(`([A-Za-z0-9_:-]+)\s*=\s*"([^"]*)"`)
	incompleteInteractiveRe = regexp.MustCompile(`(?m)(?:^|\n)[ \t]*<ElicitationsGroup(?:\s+[^>]*)?>\s*(?:<[\s\S]*)?$|(?s)<(?:FollowUp|ElicitationsGroup|Elicitation)\b[^<>]*$`)
	actionCardPlaceholderRe = regexp.MustCompile(`https?://[^ \t\r\n]+/action_card_content/[A-Za-z0-9._-]+`)
)

// RobinService chat client enum constants
const (
	ClientTypeMacOS    int32 = 21
	UISourceFullScreen int32 = 1
	RobinModeClassic   int32 = 1

	CompletenessUnspecified int32 = 0
	CompletenessPartial     int32 = 1
	CompletenessComplete    int32 = 2

	// ThinkingLevel server enum constants
	ThinkingLevelUnspecified int32 = 0
	ThinkingLevelLow         int32 = 1 // Low (speed and efficiency)
	ThinkingLevelHigh        int32 = 2 // High (very thorough)
	ThinkingLevelMedium      int32 = 4 // Medium (balanced depth)

	// FeatureMode enum constants
	FeatureModeDeepResearch     int32 = 1
	FeatureModeCanvas           int32 = 2
	FeatureModeCreateFlashCards int32 = 9
	FeatureModeCreateQuiz       int32 = 10
	FeatureModeVideoGeneration  int32 = 11
	FeatureModeImageGeneration  int32 = 14
	FeatureModeMusicGeneration  int32 = 21
	FeatureModeAgent            int32 = 22
	FeatureModeGuidedLearning   int32 = 24
	FeatureModeJanusTasks       int32 = 37
	FeatureModeRemy             int32 = 40
	FeatureModeJanusRemy        int32 = 41
	FeatureModeBlueRemy         int32 = 42
	FeatureModeChatRemy         int32 = 58

	// ClientConversationType (1.156)
	ClientConversationTypeUnspecified    int32 = 0
	ClientConversationTypeDefault        int32 = 1
	ClientConversationTypeAgent          int32 = 2
	ClientConversationTypeTopic          int32 = 3
	ClientConversationTypeDossier        int32 = 4
	ClientConversationTypeImmersiveWorld int32 = 5
	ClientConversationTypeAgentGoal      int32 = 6
	ClientConversationTypeRcs            int32 = 7

	// ClientConversationState (1.156)
	ClientConversationStateUnspecified    int32 = 0
	ClientConversationStateIdle           int32 = 1
	ClientConversationStateRunning        int32 = 2
	ClientConversationStateWaitingForUser int32 = 3
	ClientConversationStateCompleted      int32 = 4
	ClientConversationStateFailed         int32 = 5
	ClientConversationStateCancelled      int32 = 6
)

// ProcessQuery Proto2 extension field numbers
const (
	extProcessQueryInitialReq  uint32 = 1000
	extProcessQueryInitialResp uint32 = 1000

	// ProcessQueryInitialRequest internal feature extensions
	extClientGenerateFeature uint32 = 1001
	extPrefetchInputFeature  uint32 = 1004
	extHalfCloseFeature      uint32 = 1010

	// ProcessQueryRequest follow-up frame extensions
	extPrefetchInputReq uint32 = 1007

	// ProcessQueryResponse stream frame extensions
	extClientGenerateRespStream  uint32 = 1003
	extHalfCloseResp             uint32 = 1009
	extContinuationIdentifiersRs uint32 = 1014
)

// EncodeChatRequestMetadata encodes RequestMetadata for RobinService chat/streaming RPCs.
func EncodeChatRequestMetadata(locale, timeZone, deviceID string) []byte {
	if locale == "" {
		locale = "en-US"
	}
	if timeZone == "" {
		timeZone = "UTC"
	}

	loc := NewBuilder()
	loc.AppendString(1, locale)

	logMeta := NewBuilder()
	if deviceID != "" {
		logMeta.AppendString(17, strings.ToUpper(deviceID))
	}

	tz := NewBuilder()
	tz.AppendString(1, timeZone)

	b := NewBuilder()
	b.AppendMessage(2, loc.Bytes())
	b.AppendMessage(3, logMeta.Bytes())
	b.AppendInt32(4, ClientTypeMacOS)
	b.AppendInt32(5, UISourceFullScreen)
	b.AppendString(7, locale)
	b.AppendMessage(19, tz.Bytes())
	return b.Bytes()
}

// ConversationSummary is a summary of a single conversation in the list.
type ConversationSummary struct {
	ConversationID       string `json:"conversation_id"`
	Title                string `json:"title"`
	Pinned               bool   `json:"pinned"`
	Hidden               bool   `json:"hidden,omitempty"`
	IsAgentChat          bool   `json:"is_agent_chat,omitempty"`
	AgentChatStatus      int32  `json:"agent_chat_status,omitempty"`
	ConversationState    int32  `json:"conversation_state,omitempty"`
	ConversationType     int32  `json:"conversation_type,omitempty"`
	HasUnread            bool   `json:"has_unread,omitempty"`
	InProgress           bool   `json:"in_progress,omitempty"`
	TimestampUnix        int64  `json:"timestamp_unix"`
	BotID                string `json:"bot_id,omitempty"`
	ProjectID            string `json:"project_id,omitempty"`
	ParentConversationID string `json:"parent_conversation_id,omitempty"`
}

// IsAgentConversation reports whether this conversation is an agent/subagent thread.
func (c ConversationSummary) IsAgentConversation() bool {
	return c.IsAgentChat ||
		c.ConversationType == ClientConversationTypeAgent ||
		c.ConversationType == ClientConversationTypeAgentGoal
}

// ListConversationsFilter specifies server-side filter criteria for listing conversations.
type ListConversationsFilter struct {
	Pinned          bool
	IncludeHidden   bool
	BotID           string
	IncludeProjects bool
	IsAgentChat     bool
}

// ListConversationsResult holds the decoded ListConversations response.
type ListConversationsResult struct {
	Conversations []ConversationSummary `json:"conversations"`
	NextPageToken string                `json:"next_page_token,omitempty"`
}

// EncodeListConversationsRequest encodes a request to list conversations.
func EncodeListConversationsRequest(metadata []byte, pageSize int32, pageToken string) []byte {
	return EncodeListConversationsRequestWithFilter(metadata, pageSize, pageToken, ListConversationsFilter{})
}

// EncodeListConversationsRequestWithFilter encodes a list-conversations request with filter criteria.
func EncodeListConversationsRequestWithFilter(metadata []byte, pageSize int32, pageToken string, filter ListConversationsFilter) []byte {
	b := NewBuilder()
	if pageSize <= 0 {
		pageSize = 30
	}
	b.AppendInt32(1, pageSize)
	b.AppendString(2, pageToken)

	if filter.Pinned || filter.IncludeHidden || filter.BotID != "" || filter.IncludeProjects || filter.IsAgentChat {
		fb := NewBuilder()
		fb.AppendBool(1, filter.Pinned)
		fb.AppendBool(2, filter.IncludeHidden)
		fb.AppendString(3, filter.BotID)
		fb.AppendBool(4, filter.IncludeProjects)
		fb.AppendBool(5, filter.IsAgentChat)
		b.AppendMessage(3, fb.Bytes())
	}

	b.AppendMessage(4, metadata)
	return b.Bytes()
}

// DecodeListConversationsResponse decodes a ListConversations response.
func DecodeListConversationsResponse(data []byte) (*ListConversationsResult, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, err
	}
	res := &ListConversationsResult{
		Conversations: []ConversationSummary{},
	}
	for _, f := range fields {
		switch f.Num {
		case 1:
			if f.WireType != WireBytes {
				continue
			}
			conv, err := decodeConversation(f.Bytes)
			if err == nil && conv.ConversationID != "" {
				res.Conversations = append(res.Conversations, conv)
			}
		case 2:
			if f.WireType == WireBytes {
				res.NextPageToken = string(f.Bytes)
			}
		}
	}
	return res, nil
}

func decodeConversation(data []byte) (ConversationSummary, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return ConversationSummary{}, err
	}
	var c ConversationSummary
	for _, f := range fields {
		switch f.Num {
		case 1:
			c.ConversationID = string(f.Bytes)
		case 2:
			c.Title = string(f.Bytes)
		case 3:
			c.Pinned = f.Varint != 0
		case 4:
			c.Hidden = f.Varint != 0
		case 6:
			c.TimestampUnix = decodeTimestampSeconds(f.Bytes)
		case 7: // read/activity state: unread/new update when f1==1
			if f.WireType == WireBytes {
				sf, _ := ParseFields(f.Bytes)
				for _, s := range sf {
					if s.Num == 1 && s.Varint == 1 {
						c.HasUnread = true
					}
				}
			}
		case 8: // notification/unread badge
			if f.WireType == WireBytes {
				sf, _ := ParseFields(f.Bytes)
				for _, s := range sf {
					if s.Num == 2 && s.Varint != 0 {
						c.HasUnread = true
					}
				}
			}
		case 9:
			c.BotID = string(f.Bytes)
		case 13: // branched_from: extract parent conversation ID
			if f.WireType == WireBytes {
				sf, _ := ParseFields(f.Bytes)
				for _, s := range sf {
					if s.WireType == WireBytes {
						val := string(s.Bytes)
						if strings.HasPrefix(val, "c_") && c.ParentConversationID == "" {
							c.ParentConversationID = val
						}
					}
				}
			}
		case 15:
			if f.Varint != 0 {
				c.IsAgentChat = true
			}
		case 17: // agent_chat_status (1.156)
			if f.WireType == WireVarint {
				c.AgentChatStatus = int32(f.Varint)
			}
		case 19: // conversation_state (1.156)
			if f.WireType == WireVarint {
				c.ConversationState = int32(f.Varint)
				if c.ConversationState == ClientConversationStateRunning {
					c.InProgress = true
				}
			}
		case 21:
			c.ProjectID = string(f.Bytes)
		case 22: // conversation_type (1.156)
			if f.WireType == WireVarint {
				c.ConversationType = int32(f.Varint)
			}
		}
	}
	return c, nil
}

func decodeTimestampSeconds(data []byte) int64 {
	fields, err := ParseFields(data)
	if err != nil {
		return 0
	}
	for _, f := range fields {
		if f.Num == 1 && f.WireType == WireVarint {
			return int64(f.Varint)
		}
	}
	return 0
}

// TurnAttachment holds metadata for a file/image attached to a past user turn.
type TurnAttachment struct {
	Name     string `json:"name"`
	URL      string `json:"url,omitempty"`
	MimeType string `json:"mime_type,omitempty"`
	Width    int32  `json:"width,omitempty"`
	Height   int32  `json:"height,omitempty"`
}

// GeneratedImage holds metadata for an image generated in a model response.
type GeneratedImage struct {
	URL           string `json:"url"`
	Title         string `json:"title,omitempty"`
	PlaceholderID string `json:"placeholder_id,omitempty"`
}

// TurnArtifact represents a Canvas/interactive code artifact included in a model response.
type TurnArtifact struct {
	ID       string `json:"id,omitempty"`
	Title    string `json:"title"`
	Language string `json:"language,omitempty"`
	Content  string `json:"content,omitempty"`
	URL      string `json:"url,omitempty"`
}

// FollowUpPrompt represents a single confirmation-style follow-up prompt (<FollowUp>) at the bottom of a model response.
type FollowUpPrompt struct {
	Label string `json:"label"`
	Query string `json:"query"`
}

// ElicitationItem represents a single follow-up exploration card item (<Elicitation>).
type ElicitationItem struct {
	Label string `json:"label"`
	Query string `json:"query"`
}

// ElicitationsGroup represents a group of follow-up exploration suggestion cards (<ElicitationsGroup>).
type ElicitationsGroup struct {
	Message string            `json:"message,omitempty"`
	Items   []ElicitationItem `json:"items"`
}

// ToolConfirmation is a confirmation card requesting user approval (e.g., running a network command).
type ToolConfirmation struct {
	Title       string `json:"title,omitempty"`
	Description string `json:"description,omitempty"`
	Command     string `json:"command,omitempty"`
	ApproveText string `json:"approve_text,omitempty"`
	DenyText    string `json:"deny_text,omitempty"`
}

// ConversationTurn represents a single question-response turn in a conversation.
type ConversationTurn struct {
	ConversationID      string                  `json:"conversation_id"`
	RequestID           string                  `json:"request_id"`
	ResponseID          string                  `json:"response_id"`
	ParentRequestID     string                  `json:"parent_request_id,omitempty"`
	ParentResponseID    string                  `json:"parent_response_id,omitempty"`
	UserText            string                  `json:"user_text"`
	QuotedText          string                  `json:"quoted_text,omitempty"`
	UserAttachments     []TurnAttachment        `json:"user_attachments,omitempty"`
	ModelText           string                  `json:"model_text"`
	Thoughts            string                  `json:"thoughts,omitempty"`
	StatusText          string                  `json:"status_text,omitempty"`
	ToolActivities      []RemoteToolActivity    `json:"tool_activities,omitempty"`
	GeneratedImages     []GeneratedImage        `json:"generated_images,omitempty"`
	Artifacts           []TurnArtifact          `json:"artifacts,omitempty"`
	ModelFiles          []TurnAttachment        `json:"model_files,omitempty"`
	FollowUp            *FollowUpPrompt         `json:"follow_up,omitempty"`
	Elicitations        *ElicitationsGroup      `json:"elicitations,omitempty"`
	ConfirmationRequest *ToolConfirmation       `json:"confirmation_request,omitempty"`
	IsScheduledRun      bool                    `json:"is_scheduled_run,omitempty"`
	ScheduledTitle      string                  `json:"scheduled_title,omitempty"`
	ModelAttribution    string                  `json:"model_attribution,omitempty"`
	ModelDisplayName    string                  `json:"model_display_name,omitempty"`
	BardModeID          string                  `json:"bard_mode_id,omitempty"`
	CompletenessState   int32                   `json:"completeness_state,omitempty"`
	MemorySaved         bool                    `json:"memory_saved,omitempty"`
	SegmentBreaks       []ResponseSegmentBreak  `json:"segment_breaks,omitempty"`
	CollapsedBrowsers   []CollapsedBrowserBlock `json:"collapsed_browsers,omitempty"`
	Aborted             bool                    `json:"aborted,omitempty"`
	TimestampUnix       int64                   `json:"timestamp_unix"`
}

// ResponseSegmentBreak represents the Gemini 1.153 ROBINBlockNode #67 response segment break.
type ResponseSegmentBreak struct {
	PreviousSegmentID              string `json:"previous_segment_id,omitempty"`
	PreviousCreatedTimestampMicros int64  `json:"previous_created_timestamp_micros,omitempty"`
	NextSegmentID                  string `json:"next_segment_id,omitempty"`
	NextCreatedTimestampMicros     int64  `json:"next_created_timestamp_micros,omitempty"`
}

// CollapsedBrowserBlock represents the Gemini 1.153 ROBINBlockNode #66 collapsed browser action summary block.
type CollapsedBrowserBlock struct {
	State          int32  `json:"state,omitempty"`
	ConversationID string `json:"conversation_id,omitempty"`
	RequestID      string `json:"request_id,omitempty"`
}

// ListConversationTurnsResult holds the decoded ListConversationTurns response.
type ListConversationTurnsResult struct {
	Turns         []ConversationTurn `json:"turns"`
	NextPageToken string             `json:"next_page_token,omitempty"`
}

// EncodeListConversationTurnsRequest encodes a request to list conversation turns.
func EncodeListConversationTurnsRequest(metadata []byte, conversationID string, pageSize int32, pageToken string) []byte {
	b := NewBuilder()
	b.AppendString(1, conversationID)
	if pageSize <= 0 {
		pageSize = 50
	}
	b.AppendInt32(2, pageSize)
	b.AppendString(3, pageToken)
	b.AppendMessage(6, metadata)
	return b.Bytes()
}
