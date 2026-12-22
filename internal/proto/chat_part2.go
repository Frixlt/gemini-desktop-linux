package proto

import (
	"html"
	"strings"
)

// DecodeListConversationTurnsResponse decodes a ListConversationTurns response.
func DecodeListConversationTurnsResponse(data []byte) (*ListConversationTurnsResult, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, err
	}
	res := &ListConversationTurnsResult{
		Turns: []ConversationTurn{},
	}
	for _, f := range fields {
		switch f.Num {
		case 1:
			if f.WireType != WireBytes {
				continue
			}
			turn, err := decodeConversationTurn(f.Bytes)
			if err == nil {
				res.Turns = append(res.Turns, turn)
			}
		case 2:
			if f.WireType == WireBytes {
				res.NextPageToken = string(f.Bytes)
			}
		}
	}
	return res, nil
}

func decodeConversationTurn(data []byte) (ConversationTurn, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return ConversationTurn{}, err
	}
	var t ConversationTurn
	for _, f := range fields {
		switch f.Num {
		case 1: // current_turn_identifiers (ResponseIdentifiers)
			t.ConversationID, t.RequestID = decodeResponseIdentifiers(f.Bytes)
		case 2: // parent_turn_identifiers (RequestIdentifiers)
			_, t.ParentRequestID, t.ParentResponseID = decodeRequestIdentifiers(f.Bytes)
		case 3: // SavedGenerateRequest
			rf, _ := ParseFields(f.Bytes)
			for _, r := range rf {
				if r.Num == 1 && r.WireType == WireBytes { // SavedUserQuery
					qf, _ := ParseFields(r.Bytes)
					for _, q := range qf {
						switch q.Num {
						case 1:
							if q.WireType == WireBytes {
								t.UserText = string(q.Bytes)
							}
						case 5: // list of user-attached files/images
							if q.WireType == WireBytes {
								t.UserAttachments = append(t.UserAttachments, decodeSavedUserAttachments(q.Bytes)...)
							}
						}
					}
				} else if r.Num == 10 && r.WireType == WireBytes { // HighlightToAskContext
					if qt := decodeHighlightToAskContext(r.Bytes); qt != "" {
						t.QuotedText = qt
					}
				}
			}
		case 4: // SavedGenerateResponse
			var selectedID string
			var candidates []decodedModelResponse
			sf, _ := ParseFields(f.Bytes)
			for _, s := range sf {
				switch s.Num {
				case 1:
					if s.WireType == WireBytes {
						candidates = append(candidates, decodeModelResponse(s.Bytes))
					}
				case 4:
					selectedID = string(s.Bytes)
				case 5: // repeated StatusUpdateResponse (history thinking/tool summary)
					if s.WireType == WireBytes {
						st, goalTitle, acts := decodeStatusUpdateResponseDetail(s.Bytes)
						if st != "" {
							t.StatusText = st
						}
						if goalTitle != "" && t.ScheduledTitle == "" {
							t.ScheduledTitle = goalTitle
						}
						if len(acts) > 0 {
							t.ToolActivities = append(t.ToolActivities, acts...)
						}
					}
				case 11:
					t.Aborted = s.Varint != 0
				case 17:
					t.ModelAttribution = string(s.Bytes)
				case 18:
					t.BardModeID = string(s.Bytes)
				case 30:
					if s.WireType == WireBytes {
						t.ModelDisplayName = string(s.Bytes)
					}
				}
			}
			chosen := pickModelResponse(candidates, selectedID)
			t.ResponseID = chosen.ResponseID
			t.ModelText = chosen.Text
			t.Thoughts = chosen.Thoughts
			t.CompletenessState = chosen.CompletenessState
			t.MemorySaved = chosen.MemorySaved
			if len(chosen.SegmentBreaks) > 0 {
				t.SegmentBreaks = chosen.SegmentBreaks
			}
			if len(chosen.CollapsedBrowsers) > 0 {
				t.CollapsedBrowsers = chosen.CollapsedBrowsers
			}
			if len(chosen.Artifacts) > 0 {
				t.Artifacts = chosen.Artifacts
			}
			if len(chosen.ModelFiles) > 0 {
				t.ModelFiles = chosen.ModelFiles
			}
			t.FollowUp = chosen.FollowUp
			t.Elicitations = chosen.Elicitations
			t.ConfirmationRequest = chosen.ConfirmationRequest
		case 5: // Timestamp
			t.TimestampUnix = decodeTimestampSeconds(f.Bytes)
		case 17: // scheduled execution metadata (f1 == 1)
			if f.WireType == WireBytes {
				sf, _ := ParseFields(f.Bytes)
				for _, s := range sf {
					if s.Num == 1 && s.WireType == WireVarint && s.Varint != 0 {
						t.IsScheduledRun = true
					}
				}
			}
		case 18: // request_timestamp_micros (fallback when Timestamp is empty)
			if t.TimestampUnix == 0 && f.WireType == WireVarint {
				t.TimestampUnix = int64(f.Varint) / 1_000_000
			}
		}
	}
	if len(t.ToolActivities) > 1 {
		t.ToolActivities = dedupToolActivities(t.ToolActivities)
	}
	return t, nil
}

func decodeSavedUserAttachments(data []byte) []TurnAttachment {
	fields, err := ParseFields(data)
	if err != nil {
		return nil
	}
	var out []TurnAttachment
	for _, f := range fields {
		if f.WireType != WireBytes {
			continue
		}
		switch f.Num {
		case 4: // Scotty uploaded blob attachment
			af, err := ParseFields(f.Bytes)
			if err != nil {
				continue
			}
			var att TurnAttachment
			for _, a := range af {
				switch a.Num {
				case 3:
					if a.WireType == WireBytes {
						att.Name = strings.TrimSpace(string(a.Bytes))
					}
				case 4:
					if a.WireType == WireBytes {
						att.URL = strings.TrimSpace(string(a.Bytes))
					}
				case 12:
					if a.WireType == WireBytes {
						att.MimeType = strings.TrimSpace(string(a.Bytes))
					}
				case 16:
					if a.WireType == WireBytes {
						df, _ := ParseFields(a.Bytes)
						for _, d := range df {
							if d.Num == 1 && d.WireType == WireVarint {
								att.Width = int32(d.Varint)
							} else if d.Num == 2 && d.WireType == WireVarint {
								att.Height = int32(d.Varint)
							}
						}
					}
				}
			}
			if att.Name != "" || att.URL != "" {
				out = append(out, att)
			}
		case 5: // Google Drive file attachment (f1=resource_id, f2=name, f3=url/mime)
			df, err := ParseFields(f.Bytes)
			if err != nil {
				continue
			}
			var att TurnAttachment
			var resourceID string
			for _, d := range df {
				if d.WireType != WireBytes {
					continue
				}
				switch d.Num {
				case 1:
					resourceID = strings.TrimSpace(string(d.Bytes))
				case 2:
					att.Name = strings.TrimSpace(string(d.Bytes))
				case 3:
					v := strings.TrimSpace(string(d.Bytes))
					if strings.HasPrefix(v, "http://") || strings.HasPrefix(v, "https://") {
						att.URL = v
					} else if att.MimeType == "" {
						att.MimeType = v
					}
				}
			}
			if att.Name == "" && resourceID != "" {
				att.Name = "Drive: " + resourceID
			}
			if att.URL == "" && resourceID != "" {
				att.URL = "https://drive.google.com/file/d/" + resourceID + "/view"
			}
			if att.Name != "" || att.URL != "" {
				out = append(out, att)
			}
		}
	}
	return out
}

type decodedModelResponse struct {
	ResponseID          string
	Text                string
	Thoughts            string
	Artifacts           []TurnArtifact
	ModelFiles          []TurnAttachment
	FollowUp            *FollowUpPrompt
	Elicitations        *ElicitationsGroup
	ConfirmationRequest *ToolConfirmation
	CompletenessState   int32
	MemorySaved         bool
	SegmentBreaks       []ResponseSegmentBreak
	CollapsedBrowsers   []CollapsedBrowserBlock
}

func parseXMLAttrs(raw string) map[string]string {
	matches := xmlAttrRe.FindAllStringSubmatch(raw, -1)
	if len(matches) == 0 {
		return nil
	}
	out := make(map[string]string, len(matches))
	for _, m := range matches {
		out[m[1]] = strings.TrimSpace(html.UnescapeString(m[2]))
	}
	return out
}

// markdownCodeRanges returns byte ranges [start, end) for fenced code blocks (```/~~~)
// and inline code spans (`...`) in O(N) linear time.
// Following CommonMark block-first rules, fenced blocks are resolved before scanning inline spans in non-fenced regions.
func markdownCodeRanges(s string) [][2]int {
	n := len(s)
	if n == 0 {
		return nil
	}

	// Step 1: collect fenced code block (```/~~~) ranges in O(N)
	var fences [][2]int
	i := 0
	for i < n {
		nl := strings.IndexByte(s[i:], '\n')
		lineEnd := n
		nextPos := n
		if nl >= 0 {
			lineEnd = i + nl
			nextPos = lineEnd + 1
		}

		ws := i
		for ws < lineEnd && ws-i < 3 && s[ws] == ' ' {
			ws++
		}
		if ws+2 < lineEnd && (s[ws] == '`' || s[ws] == '~') {
			ch := s[ws]
			j := ws
			for j < lineEnd && s[j] == ch {
				j++
			}
			fenceLen := j - ws
			if fenceLen >= 3 && (ch != '`' || !strings.ContainsRune(s[j:lineEnd], '`')) {
				blockStart := i
				pos := nextPos
				for pos < n {
					cnl := strings.IndexByte(s[pos:], '\n')
					cLineEnd := n
					cNextPos := n
					if cnl >= 0 {
						cLineEnd = pos + cnl
						cNextPos = cLineEnd + 1
					}
					cws := pos
					for cws < cLineEnd && cws-pos < 3 && s[cws] == ' ' {
						cws++
					}
					cj := cws
					for cj < cLineEnd && s[cj] == ch {
						cj++
					}
					if cj-cws >= fenceLen && strings.TrimSpace(s[cj:cLineEnd]) == "" {
						pos = cNextPos
						break
					}
					pos = cNextPos
				}
				fences = append(fences, [2]int{blockStart, pos})
				i = pos
				continue
			}
		}
		i = nextPos
	}

	// Step 2: collect inline code spans (`...`) in non-fenced regions in O(N) using a backtick-run length index
	var ranges [][2]int
	scanInlineSegment := func(segStart, segEnd int) {
		if segStart >= segEnd || !strings.ContainsRune(s[segStart:segEnd], '`') {
			return
		}
		runsByLen := make(map[int][][2]int)
		runCursor := make(map[int]int)
		for p := segStart; p < segEnd; {
			if s[p] != '`' {
				p++
				continue
			}
			q := p
			for q < segEnd && s[q] == '`' {
				q++
			}
			runsByLen[q-p] = append(runsByLen[q-p], [2]int{p, q})
			p = q
		}
		for p := segStart; p < segEnd; {
			if s[p] != '`' {
				p++
				continue
			}
			q := p
			for q < segEnd && s[q] == '`' {
				q++
			}
			tickLen := q - p
			runs := runsByLen[tickLen]
			cur := runCursor[tickLen]
			for cur < len(runs) && runs[cur][0] < q {
				cur++
			}
			if cur < len(runs) {
				found := runs[cur][1]
				runCursor[tickLen] = cur + 1
				ranges = append(ranges, [2]int{p, found})
				p = found
				continue
			}
			runCursor[tickLen] = cur
			p = q
		}
	}

	cursor := 0
	for _, f := range fences {
		scanInlineSegment(cursor, f[0])
		ranges = append(ranges, f)
		cursor = f[1]
	}
	scanInlineSegment(cursor, n)
	return ranges
}

func overlapsAnyRange(start, end int, ranges [][2]int) bool {
	for _, r := range ranges {
		if start < r[1] && end > r[0] {
			return true
		}
		if r[0] >= end {
			break
		}
	}
	return false
}

// decodeHighlightToAskContext extracts quoted text snippets from HighlightToAskContext (#1 repeated QuotedContext -> #2 quoted_text).
func decodeHighlightToAskContext(data []byte) string {
	fields, err := ParseFields(data)
	if err != nil {
		return ""
	}
	var quotes []string
	for _, f := range fields {
		if f.Num != 1 || f.WireType != WireBytes {
			continue
		}
		qfs, qerr := ParseFields(f.Bytes)
		if qerr != nil {
			continue
		}
		for _, qf := range qfs {
			if qf.Num == 2 && qf.WireType == WireBytes {
				if s := strings.TrimSpace(string(qf.Bytes)); s != "" {
					quotes = append(quotes, s)
				}
			}
		}
	}
	return strings.Join(quotes, "\n")
}
