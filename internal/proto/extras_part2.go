package proto

import (
	"fmt"
	"math"
	"sort"
	"strings"
)

// DecodeListGeminiAppArtifactsResponse decodes a list-library-artifacts response.
func DecodeListGeminiAppArtifactsResponse(data []byte, isMedia bool) ([]AppArtifact, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, err
	}
	out := []AppArtifact{}
	for _, f := range fields {
		if f.Num != 1 || f.WireType != WireBytes {
			continue
		}
		af, err := ParseFields(f.Bytes)
		if err != nil {
			continue
		}
		item := AppArtifact{Kind: "document"}
		if isMedia {
			item.Kind = "image"
		}
		var artifactType uint64
		for _, sub := range af {
			switch sub.Num {
			case 1: // {f1: conv_id, f2: req_id}
				if sub.WireType == WireBytes {
					item.ConversationID, item.RequestID = decodeResponseIdentifiers(sub.Bytes)
				}
			case 2: // Timestamp
				if sub.WireType == WireBytes {
					item.CreatedAtUnix = decodeTimestampSeconds(sub.Bytes)
				}
			case 3: // artifact type (1|2: media, 6: canvas document)
				if sub.WireType == WireVarint {
					artifactType = sub.Varint
				}
			case 4:
				if sub.WireType == WireBytes {
					item.Title = strings.TrimSpace(string(sub.Bytes))
				}
			case 5: // payload: f1=content_preview (document), f2=image_url (media)
				if sub.WireType == WireBytes {
					pf, _ := ParseFields(sub.Bytes)
					for _, p := range pf {
						if p.WireType != WireBytes {
							continue
						}
						switch p.Num {
						case 1:
							if item.ContentPreview == "" {
								s := cleanArtifactPreview(string(p.Bytes))
								if len([]rune(s)) > 300 {
									s = string([]rune(s)[:300]) + "…"
								}
								item.ContentPreview = s
							}
						case 2:
							if item.URL == "" {
								item.URL = strings.TrimSpace(string(p.Bytes))
							}
						}
					}
				}
			case 6:
				if sub.WireType == WireBytes {
					item.ResponseID = string(sub.Bytes)
				}
			}
		}
		if artifactType == 1 || artifactType == 2 || item.URL != "" {
			item.Kind = "image"
		} else if artifactType == 6 {
			item.Kind = "document"
		}
		if item.Title == "" {
			if item.Kind == "image" {
				item.Title = "Generated image"
			} else {
				item.Title = "Canvas document"
			}
		}
		item.ID = fmt.Sprintf("art_%s_%s_%s", item.Kind, item.ConversationID, item.ResponseID)
		if item.ConversationID != "" || item.URL != "" || item.ContentPreview != "" {
			out = append(out, item)
		}
	}
	return out, nil
}

// cleanArtifactPreview strips Markdown code fences and HTML boilerplate from a Canvas document preview.
func cleanArtifactPreview(raw string) string {
	s := strings.TrimSpace(raw)
	if s == "" {
		return ""
	}
	if strings.HasPrefix(s, "```") {
		if nl := strings.IndexByte(s, '\n'); nl >= 0 {
			s = strings.TrimSpace(s[nl+1:])
		} else {
			// Strip fence tokens if only a single-line code fence header is present
			s = strings.TrimSpace(strings.TrimPrefix(s, "```"))
			if sp := strings.IndexByte(s, ' '); sp > 0 && sp < 16 {
				head := asciiLowerString(s[:sp])
				if head == "html" || head == "markdown" || head == "md" || head == "jsx" || head == "tsx" || head == "javascript" || head == "python" {
					s = strings.TrimSpace(s[sp+1:])
				}
			}
		}
	}
	s = strings.TrimSpace(strings.TrimSuffix(s, "```"))
	isHTML := hasPrefixFoldASCII(s, "<!doctype html") ||
		hasPrefixFoldASCII(s, "<html") ||
		hasPrefixFoldASCII(s, "<div") ||
		hasPrefixFoldASCII(s, "<section") ||
		hasPrefixFoldASCII(s, "<main") ||
		hasPrefixFoldASCII(s, "<article") ||
		hasPrefixFoldASCII(s, "<body") ||
		hasPrefixFoldASCII(s, "<header") ||
		hasPrefixFoldASCII(s, "<h1") ||
		hasPrefixFoldASCII(s, "<svg")
	if isHTML {
		// Prefer <title>; otherwise extract visible text excluding <style>/<script>
		if ti := indexFoldASCII(s, "<title>"); ti >= 0 {
			rest := s[ti+len("<title>"):]
			if end := indexFoldASCII(rest, "</title>"); end >= 0 {
				if title := strings.TrimSpace(rest[:end]); title != "" {
					return "HTML · " + title
				}
			}
		}
		if bi := indexFoldASCII(s, "<body"); bi >= 0 {
			if gt := strings.IndexByte(s[bi:], '>'); gt >= 0 {
				s = s[bi+gt+1:]
			}
		}
		s = stripHTMLTagsForPreview(s)
	}
	return strings.TrimSpace(strings.Join(strings.Fields(s), " "))
}

func asciiLowerByte(b byte) byte {
	if b >= 'A' && b <= 'Z' {
		return b + ('a' - 'A')
	}
	return b
}

func asciiLowerString(s string) string {
	b := []byte(s)
	for i := range b {
		b[i] = asciiLowerByte(b[i])
	}
	return string(b)
}

// hasPrefixFoldASCII compares prefixes ignoring ASCII case without altering non-ASCII Unicode byte lengths.
func hasPrefixFoldASCII(s, lowerPrefix string) bool {
	if len(s) < len(lowerPrefix) {
		return false
	}
	for i := 0; i < len(lowerPrefix); i++ {
		if asciiLowerByte(s[i]) != lowerPrefix[i] {
			return false
		}
	}
	return true
}

// indexFoldASCII finds a lowercase ASCII substring and returns its exact byte index in s.
func indexFoldASCII(s, lowerSub string) int {
	n := len(lowerSub)
	if n == 0 {
		return 0
	}
	if n > len(s) {
		return -1
	}
	limit := len(s) - n
	first := lowerSub[0]
	for i := 0; i <= limit; i++ {
		if asciiLowerByte(s[i]) != first {
			continue
		}
		matched := true
		for j := 1; j < n; j++ {
			if asciiLowerByte(s[i+j]) != lowerSub[j] {
				matched = false
				break
			}
		}
		if matched {
			return i
		}
	}
	return -1
}

// findClosingBlockTagEnd returns the byte offset immediately after the </tagName ...> closing tag.
func findClosingBlockTagEnd(s, lowerTag string) int {
	needle := "</" + lowerTag
	pos := 0
	for pos < len(s) {
		idx := indexFoldASCII(s[pos:], needle)
		if idx < 0 {
			return -1
		}
		after := pos + idx + len(needle)
		if after >= len(s) {
			return -1
		}
		next := s[after]
		if next == '>' {
			return after + 1
		}
		if next == ' ' || next == '\t' || next == '\n' || next == '\r' || next == '/' {
			if gt := strings.IndexByte(s[after:], '>'); gt >= 0 {
				return after + gt + 1
			}
			return -1
		}
		pos = after
	}
	return -1
}

func stripHTMLTagsForPreview(s string) string {
	var out strings.Builder
	for i := 0; i < len(s); {
		if s[i] != '<' {
			out.WriteByte(s[i])
			i++
			continue
		}
		gt := strings.IndexByte(s[i+1:], '>')
		if gt < 0 {
			break
		}
		tagContent := strings.TrimSpace(s[i+1 : i+1+gt])
		tagEnd := i + 1 + gt + 1
		out.WriteByte(' ')

		// Skip the entire body of non-self-closing <style>/<script> blocks.
		if len(tagContent) > 0 && tagContent[0] != '/' && tagContent[len(tagContent)-1] != '/' {
			nameEnd := 0
			for nameEnd < len(tagContent) {
				c := tagContent[nameEnd]
				if c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '/' {
					break
				}
				nameEnd++
			}
			tagName := asciiLowerString(tagContent[:nameEnd])
			if tagName == "style" || tagName == "script" {
				closeEnd := findClosingBlockTagEnd(s[tagEnd:], tagName)
				if closeEnd < 0 {
					break
				}
				i = tagEnd + closeEnd
				continue
			}
		}
		i = tagEnd
	}
	return out.String()
}

// UsageBucket represents a single account usage limit bucket (current session / weekly limit).
type UsageBucket struct {
	BucketType   int32   `json:"bucket_type"` // 1: Current usage, 2: Weekly limit
	Label        string  `json:"label"`
	UsedRatio    float32 `json:"used_ratio"` // 0.0 ~ 1.0
	ResetAtUnix  int64   `json:"reset_at_unix,omitempty"`
	RemainingVal int64   `json:"remaining_val,omitempty"`
	MaxVal       int64   `json:"max_val,omitempty"`
}

// UsageInfo holds usage summary data decoded from GetUsageInfo.
type UsageInfo struct {
	Buckets    []UsageBucket `json:"buckets"`
	NoticeText string        `json:"notice_text,omitempty"`
	SupportURL string        `json:"support_url,omitempty"`
}

// EncodeGetUsageInfoRequest encodes a request to fetch account usage limits.
func EncodeGetUsageInfoRequest(metadata []byte) []byte {
	b := NewBuilder()
	b.AppendMessage(1, metadata)
	return b.Bytes()
}

// DecodeGetUsageInfoResponse decodes an account usage limits response.
func DecodeGetUsageInfoResponse(data []byte) (*UsageInfo, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, err
	}
	info := &UsageInfo{Buckets: []UsageBucket{}}
	for _, f := range fields {
		switch f.Num {
		case 3: // repeated UsageBucket
			if f.WireType != WireBytes {
				continue
			}
			bf, err := ParseFields(f.Bytes)
			if err != nil {
				continue
			}
			var b UsageBucket
			for _, sub := range bf {
				switch sub.Num {
				case 1:
					if sub.WireType == WireVarint {
						b.BucketType = int32(sub.Varint)
					}
				case 2:
					if sub.WireType == WireBytes {
						df, _ := ParseFields(sub.Bytes)
						for _, d := range df {
							switch d.Num {
							case 1:
								if d.WireType == WireBytes {
									b.ResetAtUnix = decodeTimestampSeconds(d.Bytes)
								}
							case 2:
								if d.WireType == WireFixed32 {
									b.UsedRatio = math.Float32frombits(d.Fixed32)
								}
							case 3:
								if d.WireType == WireBytes {
									b.Label = strings.TrimSpace(string(d.Bytes))
								}
							case 5:
								if d.WireType == WireVarint {
									b.RemainingVal = int64(d.Varint)
								}
							case 6:
								if d.WireType == WireVarint {
									b.MaxVal = int64(d.Varint)
								}
							}
						}
					}
				}
			}
			if b.Label == "" {
				switch b.BucketType {
				case 1:
					b.Label = "Current usage"
				case 2:
					b.Label = "Weekly limit"
				default:
					b.Label = "Usage limit"
				}
			}
			ratio := float64(b.UsedRatio)
			if math.IsNaN(ratio) || math.IsInf(ratio, 0) || b.UsedRatio < 0 {
				b.UsedRatio = 0
			} else if b.UsedRatio > 1 {
				b.UsedRatio = 1
			}
			info.Buckets = append(info.Buckets, b)
		case 4: // notice text & support link
			if f.WireType == WireBytes {
				nf, _ := ParseFields(f.Bytes)
				for _, n := range nf {
					if n.WireType != WireBytes {
						continue
					}
					switch n.Num {
					case 1:
						info.NoticeText = strings.TrimSpace(string(n.Bytes))
					case 2:
						info.SupportURL = strings.TrimSpace(string(n.Bytes))
					}
				}
			}
		}
	}
	// Field 3 is serialized as a protobuf map entry with non-deterministic iteration order;
	// stably sort by BucketType (1: Current usage, 2: Weekly limit, others ascending).
	sort.SliceStable(info.Buckets, func(i, j int) bool {
		return usageBucketSortKey(info.Buckets[i]) < usageBucketSortKey(info.Buckets[j])
	})
	return info, nil
}

func usageBucketSortKey(b UsageBucket) int32 {
	if b.BucketType > 0 {
		return b.BucketType
	}
	switch strings.TrimSpace(b.Label) {
	case "Current usage":
		return 1
	case "Weekly limit":
		return 2
	default:
		return math.MaxInt32
	}
}

// EncodeCreateSharedConversationRequest encodes a request to create a conversation share link.
func EncodeCreateSharedConversationRequest(metadata []byte, conversationID, title string) []byte {
	convTarget := NewBuilder()
	convTarget.AppendString(1, conversationID)

	target := NewBuilder()
	target.AppendMessage(1, convTarget.Bytes())

	b := NewBuilder()
	b.AppendMessage(1, target.Bytes())
	b.AppendString(2, strings.TrimSpace(title))
	b.AppendMessage(4, metadata)
	return b.Bytes()
}
