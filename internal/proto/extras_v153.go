package proto

import "strings"

// =========================================================================
// Observed Gemini.app 1.153.4.1690 Protobuf codec
//   - BatchPinConversations (ROBINBatchPinConversationsRequest)
//   - ListImports / DeleteImport (ClientListImports*, ClientDeleteImport*)
//   - MessageTree BlockNode #66 (CollapsedBrowserBlock) / #67 (ResponseSegmentBreak)
// =========================================================================

// ImportEntry represents a single external AI conversation import history entry (ImportMetadata).
type ImportEntry struct {
	ID                  string   `json:"id"`
	ImportTimestampUnix int64    `json:"import_timestamp_unix,omitempty"`
	ConversationIDs     []string `json:"conversation_ids,omitempty"`
	ConversationCount   int      `json:"conversation_count"`
	Status              int32    `json:"status,omitempty"`
	StatusLabel         string   `json:"status_label,omitempty"`
}

// ImportStatusLabel converts an ImportMetadata.status enum code to a display string.
func ImportStatusLabel(status int32) string {
	switch status {
	case 1:
		return "in_progress"
	case 2:
		return "completed"
	case 3:
		return "failed"
	case 4:
		return "deleted"
	default:
		return "unspecified"
	}
}

// EncodeBatchPinConversationsRequest encodes ROBINBatchPinConversationsRequest.
//
//	1: repeated string conversation_ids
//	2: bool pinned
//	3: RequestMetadata metadata
func EncodeBatchPinConversationsRequest(metadata []byte, conversationIDs []string, pinned bool) []byte {
	b := NewBuilder()
	for _, cid := range conversationIDs {
		cid = strings.TrimSpace(cid)
		if cid != "" {
			b.AppendString(1, cid)
		}
	}
	b.AppendBool(2, pinned)
	if len(metadata) > 0 {
		b.AppendMessage(3, metadata)
	}
	return b.Bytes()
}

// EncodeListImportsRequest encodes ClientListImportsRequest.
//
//	1: RequestMetadata metadata
func EncodeListImportsRequest(metadata []byte) []byte {
	b := NewBuilder()
	if len(metadata) > 0 {
		b.AppendMessage(1, metadata)
	}
	return b.Bytes()
}

// DecodeListImportsResponse decodes the ImportEntry list from ClientListImportsResponse.
//
//	1: repeated ImportMetadata entries
//	2: ResponseMetadata response_metadata
func DecodeListImportsResponse(data []byte) ([]ImportEntry, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, err
	}
	out := make([]ImportEntry, 0)
	for _, f := range fields {
		if f.Num != 1 || f.WireType != WireBytes {
			continue
		}
		entry, derr := decodeImportMetadata(f.Bytes)
		if derr == nil && entry.ID != "" {
			out = append(out, entry)
		}
	}
	return out, nil
}

// decodeImportMetadata decodes assistant.lamda.conversation.ImportMetadata.
//
//	1: string id
//	2: google.protobuf.Timestamp import_timestamp
//	3: repeated ConversationMetadata conversation_metadata (1: string id)
//	4: enum status
func decodeImportMetadata(data []byte) (ImportEntry, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return ImportEntry{}, err
	}
	var e ImportEntry
	for _, f := range fields {
		switch f.Num {
		case 1:
			if f.WireType == WireBytes {
				e.ID = strings.TrimSpace(string(f.Bytes))
			}
		case 2:
			if f.WireType == WireBytes {
				e.ImportTimestampUnix = decodeTimestampSeconds(f.Bytes)
			} else if f.WireType == WireVarint {
				// Allow microseconds/seconds fallback
				v := int64(f.Varint)
				if v > 1_000_000_000_000 {
					v /= 1_000_000
				}
				e.ImportTimestampUnix = v
			}
		case 3:
			if f.WireType == WireBytes {
				cmf, _ := ParseFields(f.Bytes)
				for _, cm := range cmf {
					if cm.Num == 1 && cm.WireType == WireBytes {
						cid := strings.TrimSpace(string(cm.Bytes))
						if cid != "" {
							e.ConversationIDs = append(e.ConversationIDs, cid)
						}
					}
				}
			}
		case 4:
			if f.WireType == WireVarint {
				e.Status = int32(f.Varint)
			}
		}
	}
	e.ConversationCount = len(e.ConversationIDs)
	e.StatusLabel = ImportStatusLabel(e.Status)
	return e, nil
}

// EncodeDeleteImportRequest encodes ClientDeleteImportRequest.
//
//	1: string import_id
//	2: RequestMetadata metadata
func EncodeDeleteImportRequest(metadata []byte, importID string) []byte {
	b := NewBuilder()
	b.AppendString(1, strings.TrimSpace(importID))
	if len(metadata) > 0 {
		b.AppendMessage(2, metadata)
	}
	return b.Bytes()
}

// decodeMessageTreeExtras extracts Gemini 1.153 blocks (#66 collapsed_browser_block, #67 response_segment_break)
// and model-attached file blocks (FileBlock, etc.) from BlockNode(f1) inside ModelResponse.MessageTree(f5).
func decodeMessageTreeExtras(data []byte) ([]ResponseSegmentBreak, []CollapsedBrowserBlock, []TurnAttachment) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, nil, nil
	}
	var segBreaks []ResponseSegmentBreak
	var browsers []CollapsedBrowserBlock
	var modelFiles []TurnAttachment
	seenFiles := make(map[string]struct{})

	for _, f := range fields {
		if f.Num != 1 || f.WireType != WireBytes {
			continue
		}
		nfs, nerr := ParseFields(f.Bytes)
		if nerr != nil {
			continue
		}
		for _, nf := range nfs {
			if nf.WireType != WireBytes {
				continue
			}
			switch nf.Num {
			case 66: // collapsed_browser_block
				if cb, ok := decodeCollapsedBrowserBlock(nf.Bytes); ok {
					browsers = append(browsers, cb)
				}
			case 67: // response_segment_break
				if sb, ok := decodeResponseSegmentBreak(nf.Bytes); ok {
					segBreaks = append(segBreaks, sb)
				}
			default:
				// Skip plain content fields (text/header/code) and search for FileBlock containing file metadata (URL+filename/MIME)
				if nf.Num >= 10 {
					if att, ok := extractFileAttachmentFromBlock(nf.Bytes, 0); ok {
						dedupKey := att.URL + "|" + att.Name
						if _, dup := seenFiles[dedupKey]; !dup {
							seenFiles[dedupKey] = struct{}{}
							modelFiles = append(modelFiles, att)
						}
					}
				}
			}
		}
	}
	return segBreaks, browsers, modelFiles
}

func isLikelyDownloadableFileURL(u string) bool {
	lu := strings.ToLower(u)
	if !strings.HasPrefix(lu, "https://") {
		return false
	}
	// Exclude image generation / Canvas placeholder URLs handled by separate renderers
	if strings.Contains(lu, "googleusercontent.com/image_generation_content/") ||
		strings.Contains(lu, "googleusercontent.com/immersive_entry_chip/") {
		return false
	}
	return strings.Contains(lu, "googleusercontent.com") ||
		strings.Contains(lu, "storage.googleapis.com") ||
		strings.Contains(lu, "drive.google.com") ||
		strings.Contains(lu, "docs.google.com") ||
		strings.Contains(lu, "contrib") ||
		strings.Contains(lu, ".pdf")
}

func looksLikeFilename(s string) bool {
	if len(s) < 3 || len(s) > 200 || strings.ContainsAny(s, "\r\n\t/\\") {
		return false
	}
	dot := strings.LastIndexByte(s, '.')
	if dot <= 0 || dot >= len(s)-1 {
		return false
	}
	ext := strings.ToLower(s[dot+1:])
	switch ext {
	case "pdf", "docx", "doc", "xlsx", "xls", "csv", "pptx", "ppt",
		"zip", "tar", "gz", "txt", "md", "html", "htm", "json", "xml",
		"py", "js", "ts", "rs", "go", "c", "cpp", "java", "sh",
		"png", "jpg", "jpeg", "webp", "svg", "mp3", "wav", "mp4":
		return true
	default:
		return false
	}
}

func looksLikeFileMime(s string) bool {
	ls := strings.ToLower(s)
	return ls == "application/pdf" ||
		strings.HasPrefix(ls, "application/vnd.") ||
		ls == "application/zip" ||
		ls == "application/octet-stream" ||
		ls == "text/csv" ||
		ls == "text/plain" ||
		ls == "text/markdown" ||
		ls == "text/html"
}

func extractFileAttachmentFromBlock(data []byte, depth int) (TurnAttachment, bool) {
	if depth > 4 || len(data) < 6 {
		return TurnAttachment{}, false
	}
	fields, err := ParseFields(data)
	if err != nil || len(fields) == 0 {
		return TurnAttachment{}, false
	}
	var att TurnAttachment
	for _, f := range fields {
		if f.WireType != WireBytes || len(f.Bytes) == 0 {
			continue
		}
		// First inspect UTF-8 string candidates
		if isPrintableUTF8(f.Bytes) {
			s := strings.TrimSpace(string(f.Bytes))
			if att.URL == "" && isLikelyDownloadableFileURL(s) {
				att.URL = s
				continue
			}
			if att.MimeType == "" && looksLikeFileMime(s) {
				att.MimeType = s
				continue
			}
			if att.Name == "" && looksLikeFilename(s) {
				att.Name = s
				continue
			}
		}
		// Inspect nested messages
		if sub, ok := extractFileAttachmentFromBlock(f.Bytes, depth+1); ok {
			if att.URL == "" && sub.URL != "" {
				att.URL = sub.URL
			}
			if att.Name == "" && sub.Name != "" {
				att.Name = sub.Name
			}
			if att.MimeType == "" && sub.MimeType != "" {
				att.MimeType = sub.MimeType
			}
		}
	}
	if att.URL != "" && (att.Name != "" || att.MimeType != "") {
		if att.Name == "" {
			if strings.EqualFold(att.MimeType, "application/pdf") {
				att.Name = "document.pdf"
			} else {
				att.Name = "file"
			}
		}
		return att, true
	}
	return TurnAttachment{}, false
}

func isPrintableUTF8(b []byte) bool {
	if len(b) == 0 || len(b) > 2048 {
		return false
	}
	for _, c := range b {
		if c < 0x20 && c != '\t' {
			return false
		}
	}
	return true
}

func decodeCollapsedBrowserBlock(data []byte) (CollapsedBrowserBlock, bool) {
	fields, err := ParseFields(data)
	if err != nil {
		return CollapsedBrowserBlock{}, false
	}
	var cb CollapsedBrowserBlock
	for _, f := range fields {
		switch f.Num {
		case 1:
			if f.WireType == WireVarint {
				cb.State = int32(f.Varint)
			}
		case 2:
			if f.WireType == WireBytes {
				cb.ConversationID = strings.TrimSpace(string(f.Bytes))
			}
		case 3:
			if f.WireType == WireBytes {
				cb.RequestID = strings.TrimSpace(string(f.Bytes))
			}
		}
	}
	if cb.State == 0 && cb.ConversationID == "" && cb.RequestID == "" {
		return CollapsedBrowserBlock{}, false
	}
	return cb, true
}

func decodeResponseSegmentBreak(data []byte) (ResponseSegmentBreak, bool) {
	fields, err := ParseFields(data)
	if err != nil {
		return ResponseSegmentBreak{}, false
	}
	var sb ResponseSegmentBreak
	for _, f := range fields {
		switch f.Num {
		case 1:
			if f.WireType == WireBytes {
				sb.PreviousSegmentID = strings.TrimSpace(string(f.Bytes))
			}
		case 2:
			if f.WireType == WireVarint {
				sb.PreviousCreatedTimestampMicros = int64(f.Varint)
			}
		case 3:
			if f.WireType == WireBytes {
				sb.NextSegmentID = strings.TrimSpace(string(f.Bytes))
			}
		case 4:
			if f.WireType == WireVarint {
				sb.NextCreatedTimestampMicros = int64(f.Varint)
			}
		}
	}
	if sb.PreviousSegmentID == "" && sb.NextSegmentID == "" && sb.PreviousCreatedTimestampMicros == 0 && sb.NextCreatedTimestampMicros == 0 {
		return ResponseSegmentBreak{}, false
	}
	return sb, true
}
