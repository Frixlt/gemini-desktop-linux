package proto

import (
	"strings"
)

func extractActionCardConfirmation(modelRespFields []Field, hasPlaceholder bool) *ToolConfirmation {
	var best *ToolConfirmation
	bestScore := 0
	for _, f := range modelRespFields {
		if f.WireType != WireBytes || len(f.Bytes) < 6 {
			continue
		}
		// Skip known text/id/thought/artifact fields.
		if f.Num == 1 || f.Num == 2 || f.Num == 4 || f.Num == 12 || f.Num == 13 {
			continue
		}
		var cand ToolConfirmation
		budget := cardTraversalBudget{
			nodesLeft: maxConfirmationCardNodes,
			bytesLeft: maxConfirmationCardBytes,
		}
		collectConfirmationCardStrings(f.Bytes, 0, &cand, false, &budget)
		score := 0
		if cand.ApproveText != "" {
			score += 3
		}
		if cand.DenyText != "" {
			score += 3
		}
		if cand.Title != "" {
			score += 2
		}
		if cand.Description != "" {
			score += 2
		}
		if cand.Command != "" {
			score += 2
		}
		valid := (hasPlaceholder && (cand.ApproveText != "" || cand.DenyText != "" || (cand.Title != "" && (cand.Description != "" || cand.Command != "")))) ||
			(!hasPlaceholder && cand.ApproveText != "" && cand.DenyText != "" && cand.Command != "")
		if valid && score > bestScore {
			c := cand
			best = &c
			bestScore = score
		}
	}
	if best == nil {
		return nil
	}
	if best.ApproveText == "" {
		best.ApproveText = "Allow"
	}
	if best.DenyText == "" {
		best.DenyText = "Cancel"
	}
	return best
}

func detectToolConfirmation(text string) *ToolConfirmation {
	t := strings.TrimSpace(text)
	if t == "" || len(t) > 1200 {
		return nil
	}
	low := strings.ToLower(t)
	isRuConfirm := (strings.Contains(low, "выполнить команду") && (strings.Contains(low, "доступ к сети") || strings.Contains(low, "требуется") || strings.Contains(low, "разреш"))) ||
		(strings.Contains(low, "требуется ваше подтверждение") || strings.Contains(low, "требуется разрешение"))
	isEnConfirm := (strings.Contains(low, "run a command") && (strings.Contains(low, "network access") || strings.Contains(low, "requires"))) ||
		strings.Contains(low, "needs your permission") || strings.Contains(low, "requires your approval")
	if !isRuConfirm && !isEnConfirm {
		return nil
	}
	if isRuConfirm {
		return &ToolConfirmation{
			Title:       "Выполнить команду",
			ApproveText: "Разрешить",
			DenyText:    "Отклонить",
		}
	}
	return &ToolConfirmation{
		Title:       "Run command",
		ApproveText: "Allow",
		DenyText:    "Deny",
	}
}

func decodeTurnArtifact(data []byte) (TurnArtifact, bool) {
	fields, err := ParseFields(data)
	if err != nil {
		return TurnArtifact{}, false
	}
	var art TurnArtifact
	var fencedFallback string
	for _, f := range fields {
		if f.WireType != WireBytes {
			continue
		}
		switch f.Num {
		case 1: // metadata (f1=ID/filename, f13=language)
			mf, _ := ParseFields(f.Bytes)
			for _, m := range mf {
				if m.WireType != WireBytes {
					continue
				}
				switch m.Num {
				case 1:
					art.ID = strings.TrimSpace(string(m.Bytes))
				case 13:
					if art.Language == "" {
						art.Language = strings.TrimSpace(string(m.Bytes))
					}
				}
			}
		case 3: // body container (f1.f5.{f1: code, f2: lang})
			f1s, _ := ParseFields(f.Bytes)
			for _, f1 := range f1s {
				if f1.Num != 1 || f1.WireType != WireBytes {
					continue
				}
				f5s, _ := ParseFields(f1.Bytes)
				for _, f5 := range f5s {
					if f5.Num != 5 || f5.WireType != WireBytes {
						continue
					}
					cfs, _ := ParseFields(f5.Bytes)
					for _, cf := range cfs {
						if cf.WireType != WireBytes {
							continue
						}
						switch cf.Num {
						case 1:
							if len(cf.Bytes) > 0 {
								art.Content = string(cf.Bytes)
							}
						case 2:
							if len(cf.Bytes) > 0 {
								art.Language = strings.TrimSpace(string(cf.Bytes))
							}
						}
					}
				}
			}
		case 4: // fallback body with code fences
			if len(f.Bytes) > 0 {
				fencedFallback = string(f.Bytes)
			}
		case 6: // title
			art.Title = strings.TrimSpace(string(f.Bytes))
		case 7: // web Canvas URL
			art.URL = strings.TrimSpace(string(f.Bytes))
		}
	}
	if art.Content == "" && fencedFallback != "" {
		art.Content = stripOuterCodeFence(fencedFallback)
	}
	if art.Title == "" && art.ID != "" {
		art.Title = art.ID
	}
	if art.Title == "" && art.Content == "" && art.URL == "" {
		return TurnArtifact{}, false
	}
	return art, true
}

func stripOuterCodeFence(s string) string {
	trimmed := strings.TrimSpace(s)
	if !strings.HasPrefix(trimmed, "```") {
		return s
	}
	idx := strings.IndexByte(trimmed, '\n')
	if idx < 0 {
		return s
	}
	body := trimmed[idx+1:]
	if strings.HasSuffix(body, "```") {
		body = strings.TrimSuffix(body, "```")
		body = strings.TrimSuffix(body, "\n")
	}
	return body
}

func pickModelResponse(candidates []decodedModelResponse, selectedID string) decodedModelResponse {
	if len(candidates) == 0 {
		return decodedModelResponse{}
	}
	if selectedID != "" {
		for _, c := range candidates {
			if c.ResponseID == selectedID {
				return c
			}
		}
	}
	return candidates[0]
}

func decodeDisplayText(data []byte) string {
	fields, _ := ParseFields(data)
	for _, f := range fields {
		if f.Num == 1 && f.WireType == WireBytes {
			return string(f.Bytes)
		}
	}
	return ""
}

func decodeResponseIdentifiers(data []byte) (convID, reqID string) {
	fields, _ := ParseFields(data)
	for _, f := range fields {
		switch f.Num {
		case 1:
			convID = string(f.Bytes)
		case 2:
			reqID = string(f.Bytes)
		}
	}
	return convID, reqID
}

func decodeRequestIdentifiers(data []byte) (convID, parentReqID, parentRespID string) {
	fields, _ := ParseFields(data)
	for _, f := range fields {
		switch f.Num {
		case 1:
			convID = string(f.Bytes)
		case 2:
			parentReqID = string(f.Bytes)
		case 3:
			parentRespID = string(f.Bytes)
		}
	}
	return convID, parentReqID, parentRespID
}

// ChatAttachment holds a Scotty uploaded blob, inline raw content, or Google Drive file metadata to attach to a user query.
type ChatAttachment struct {
	BlobID          string `json:"blob_id,omitempty"`
	FileType        int32  `json:"file_type,omitempty"`
	MimeType        string `json:"mime_type,omitempty"`
	FileSource      int32  `json:"file_source,omitempty"`
	CacheKey        string `json:"cache_key,omitempty"`
	Name            string `json:"name,omitempty"`
	DriveResourceID string `json:"drive_resource_id,omitempty"`
	RawData         []byte `json:"-"`
}

const (
	FileSourceUnspecified   int32 = 0
	FileSourceUserUploaded  int32 = 1
	FileSourceScreenContext int32 = 9

	FileProcessingStatusUnspecified int32 = 0
	FileProcessingStatusSuccess     int32 = 1
	FileProcessingStatusInProgress  int32 = 2
)

// ProcessFileResult holds the decoded RobinService/ProcessFile response.
type ProcessFileResult struct {
	BlobID           string
	CacheKey         string
	ProcessingStatus int32
}

// EncodeProcessFileRequest encodes ProcessFileRequest(1: attachment, 2: metadata).
func EncodeProcessFileRequest(metadata []byte, att ChatAttachment) []byte {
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

	req := NewBuilder()
	req.AppendMessage(1, uqa.Bytes())
	req.AppendMessage(2, metadata)
	return req.Bytes()
}

// DecodeProcessFileResponse decodes ProcessFileResponse(1: file_attachment, 2: processing_status, 3: processed_file_data).
func DecodeProcessFileResponse(data []byte) (*ProcessFileResult, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, err
	}
	res := &ProcessFileResult{}
	for _, f := range fields {
		switch f.Num {
		case 1: // file_attachment (UserQueryAttachment)
			if f.WireType == WireBytes {
				afs, _ := ParseFields(f.Bytes)
				for _, af := range afs {
					if af.Num == 1 && af.WireType == WireBytes { // blob
						bfs, _ := ParseFields(af.Bytes)
						for _, bf := range bfs {
							if bf.Num == 1 && bf.WireType == WireBytes && len(bf.Bytes) > 0 {
								res.BlobID = string(bf.Bytes)
							} else if bf.Num == 5 && bf.WireType == WireBytes && len(bf.Bytes) > 0 && res.CacheKey == "" {
								res.CacheKey = string(bf.Bytes)
							}
						}
					}
				}
			}
		case 2: // processing_status
			if f.WireType == WireVarint {
				res.ProcessingStatus = int32(f.Varint)
			}
		case 3: // processed_file_data (1: cache_key)
			if f.WireType == WireBytes {
				pfs, _ := ParseFields(f.Bytes)
				for _, pf := range pfs {
					if pf.Num == 1 && pf.WireType == WireBytes && len(pf.Bytes) > 0 {
						res.CacheKey = string(pf.Bytes)
					}
				}
			}
		}
	}
	return res, nil
}

// ChatQueryParams holds parameters for sending a ProcessQuery streaming request.
type ChatQueryParams struct {
	Text                 string `json:"text"`
	QuotedText           string `json:"quoted_text,omitempty"`
	ConversationID       string `json:"conversation_id,omitempty"`
	ParentRequestID      string `json:"parent_request_id,omitempty"`
	ParentResponseID     string `json:"parent_response_id,omitempty"`
	Temporary            bool   `json:"temporary,omitempty"`
	BotID                string `json:"bot_id,omitempty"`
	ProjectID            string `json:"project_id,omitempty"`
	ModeCategory         int32  `json:"mode_category,omitempty"`
	ThinkingLevel        int32  `json:"thinking_level,omitempty"`
	ModeVariantID        string `json:"mode_variant_id,omitempty"`
	SkipThinking         bool   `json:"skip_thinking,omitempty"`
	AgentTask            bool   `json:"agent_task,omitempty"`
	AgentDirectMessage   bool   `json:"agent_direct_message,omitempty"`
	FeatureMode          int32  `json:"feature_mode,omitempty"`
	PersonalIntelligence bool   `json:"personal_intelligence,omitempty"`
	// FastComputerUse routes a single request to the Live API instead of regular Gemini chat.
	FastComputerUse      bool             `json:"fast_computer_use,omitempty"`
	TargetDeviceID       string           `json:"target_device_id,omitempty"`
	TargetDeviceName     string           `json:"target_device_name,omitempty"`
	TargetDeliveryToken  string           `json:"-"`
	TargetDesktopInfoRaw []byte           `json:"-"`
	TargetIsLocalSession bool             `json:"target_is_local_session,omitempty"`
	Locale               string           `json:"locale,omitempty"`
	FilePaths            []string         `json:"file_paths,omitempty"`
	Attachments          []ChatAttachment `json:"attachments,omitempty"`
}
