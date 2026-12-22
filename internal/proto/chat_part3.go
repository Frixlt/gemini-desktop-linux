package proto

import (
	"regexp"
	"strings"
)

// replaceOutsideCodeWithRanges replaces only regex matches outside precomputed codeRanges
// and returns updated codeRanges shifted to account for length changes.
func replaceOutsideCodeWithRanges(
	s string,
	codeRanges [][2]int,
	re *regexp.Regexp,
	fn func(match string, submatches []string) string,
) (string, [][2]int) {
	idxs := re.FindAllStringSubmatchIndex(s, -1)
	if len(idxs) == 0 {
		return s, codeRanges
	}
	var out strings.Builder
	var nextRanges [][2]int
	if len(codeRanges) > 0 {
		nextRanges = make([][2]int, 0, len(codeRanges))
	}
	rangeIdx := 0
	offsetDelta := 0
	last := 0
	replaced := false
	for _, idx := range idxs {
		start, end := idx[0], idx[1]
		if overlapsAnyRange(start, end, codeRanges) {
			continue
		}
		for rangeIdx < len(codeRanges) && codeRanges[rangeIdx][1] <= start {
			r := codeRanges[rangeIdx]
			nextRanges = append(nextRanges, [2]int{r[0] + offsetDelta, r[1] + offsetDelta})
			rangeIdx++
		}
		subs := make([]string, len(idx)/2)
		for g := 0; g < len(idx); g += 2 {
			if idx[g] >= 0 && idx[g+1] >= 0 {
				subs[g/2] = s[idx[g]:idx[g+1]]
			}
		}
		rep := fn(s[start:end], subs)
		out.WriteString(s[last:start])
		out.WriteString(rep)
		offsetDelta += len(rep) - (end - start)
		last = end
		replaced = true
	}
	if !replaced {
		return s, codeRanges
	}
	for rangeIdx < len(codeRanges) {
		r := codeRanges[rangeIdx]
		nextRanges = append(nextRanges, [2]int{r[0] + offsetDelta, r[1] + offsetDelta})
		rangeIdx++
	}
	out.WriteString(s[last:])
	return out.String(), nextRanges
}

// extractInteractiveSuggestions extracts <FollowUp> and <ElicitationsGroup> tags from DisplayText(f2)
// into structured suggestions and strips those XML blocks and any incomplete streaming tail from the body.
func extractInteractiveSuggestions(raw string) (string, *FollowUpPrompt, *ElicitationsGroup, bool) {
	return extractInteractiveSuggestionsWithMode(raw, true)
}

func extractInteractiveSuggestionsWithMode(raw string, allowIncompleteTail bool) (string, *FollowUpPrompt, *ElicitationsGroup, bool) {
	if !strings.Contains(raw, "<FollowUp") &&
		!strings.Contains(raw, "<ElicitationsGroup") &&
		!strings.Contains(raw, "<Elicitation") {
		return raw, nil, nil, false
	}

	var followUp *FollowUpPrompt
	var elicitations *ElicitationsGroup
	hadTag := false

	codeRanges := markdownCodeRanges(raw)

	cleaned, codeRanges := replaceOutsideCodeWithRanges(raw, codeRanges, followUpTagRe, func(_ string, sub []string) string {
		hadTag = true
		if len(sub) >= 2 && followUp == nil {
			attrs := parseXMLAttrs(sub[1])
			label := attrs["label"]
			query := attrs["query"]
			if query == "" {
				query = label
			}
			if label != "" {
				followUp = &FollowUpPrompt{Label: label, Query: query}
			}
		}
		return ""
	})

	cleaned, codeRanges = replaceOutsideCodeWithRanges(cleaned, codeRanges, elicitationsGroupRe, func(_ string, sub []string) string {
		hadTag = true
		if len(sub) >= 3 {
			attrs := parseXMLAttrs(sub[1])
			msg := attrs["message"]
			var items []ElicitationItem
			for _, im := range elicitationItemRe.FindAllStringSubmatch(sub[2], -1) {
				if len(im) < 2 {
					continue
				}
				ia := parseXMLAttrs(im[1])
				label := ia["label"]
				query := ia["query"]
				if query == "" {
					query = label
				}
				if label != "" {
					items = append(items, ElicitationItem{Label: label, Query: query})
				}
			}
			if len(items) > 0 && elicitations == nil {
				elicitations = &ElicitationsGroup{Message: msg, Items: items}
			}
		}
		return ""
	})

	// Mask unclosed XML tags in the trailing region after the last code range during streaming (incomplete response).
	if allowIncompleteTail {
		tailStart := 0
		if len(codeRanges) > 0 {
			tailStart = codeRanges[len(codeRanges)-1][1]
		}
		if tailStart < len(cleaned) {
			if loc := incompleteInteractiveRe.FindStringIndex(cleaned[tailStart:]); loc != nil {
				cut := tailStart + loc[0]
				if !overlapsAnyRange(cut, tailStart+loc[1], codeRanges) {
					hadTag = true
					cleaned = cleaned[:cut]
				}
			}
		}
	}

	if hadTag {
		cleaned = strings.TrimRight(cleaned, " \t\r\n")
	}
	return cleaned, followUp, elicitations, hadTag
}

// stripFlattenedSuggestions removes flattened FollowUp/ElicitationsGroup labels appended to the tail
// of server-cleaned text (f4) to avoid duplicating cards in the body.
func stripFlattenedSuggestions(clean string, followUp *FollowUpPrompt, elicitations *ElicitationsGroup) (string, bool) {
	trimmed := strings.TrimRight(clean, " \t\r\n")
	strippedAny := false

	if elicitations != nil && len(elicitations.Items) > 0 {
		var lines []string
		if elicitations.Message != "" {
			lines = append(lines, elicitations.Message)
		}
		for _, item := range elicitations.Items {
			lines = append(lines, item.Label)
		}
		suffix := strings.Join(lines, "\n")
		if strings.HasSuffix(trimmed, suffix) {
			trimmed = strings.TrimRight(strings.TrimSuffix(trimmed, suffix), " \t\r\n")
			strippedAny = true
		}
	}

	if followUp != nil && followUp.Label != "" {
		if strings.HasSuffix(trimmed, followUp.Label) {
			trimmed = strings.TrimRight(strings.TrimSuffix(trimmed, followUp.Label), " \t\r\n")
			strippedAny = true
		}
	}

	return trimmed, strippedAny
}

func decodeModelResponse(data []byte) decodedModelResponse {
	var out decodedModelResponse
	var displayText, cleanText string
	fields, _ := ParseFields(data)
	for _, f := range fields {
		switch f.Num {
		case 1:
			out.ResponseID = string(f.Bytes)
		case 2: // DisplayText
			displayText = decodeDisplayText(f.Bytes)
		case 4: // cleaned Markdown text with citation markup stripped
			if f.WireType == WireBytes && len(f.Bytes) > 0 {
				cleanText = string(f.Bytes)
			}
		case 5: // MessageTree (f1: repeated BlockNode)
			if f.WireType == WireBytes {
				sbs, cbs, mfs := decodeMessageTreeExtras(f.Bytes)
				if len(sbs) > 0 {
					out.SegmentBreaks = append(out.SegmentBreaks, sbs...)
				}
				if len(cbs) > 0 {
					out.CollapsedBrowsers = append(out.CollapsedBrowsers, cbs...)
				}
				if len(mfs) > 0 {
					out.ModelFiles = append(out.ModelFiles, mfs...)
				}
			}
		case 12: // Thoughts
			tfs, _ := ParseFields(f.Bytes)
			for _, tf := range tfs {
				if tf.Num == 1 && tf.WireType == WireBytes {
					out.Thoughts = decodeDisplayText(tf.Bytes)
				}
			}
		case 13: // Canvas / Immersive artifact
			if f.WireType == WireBytes {
				if art, ok := decodeTurnArtifact(f.Bytes); ok {
					out.Artifacts = append(out.Artifacts, art)
					// Also expose file artifacts (e.g., PDFs) that have a download URL and no body code in ModelFiles
					if art.URL != "" && strings.TrimSpace(art.Content) == "" {
						mime := ""
						if strings.HasSuffix(strings.ToLower(art.Title), ".pdf") ||
							strings.EqualFold(art.Language, "pdf") {
							mime = "application/pdf"
						}
						out.ModelFiles = append(out.ModelFiles, TurnAttachment{
							Name:     art.Title,
							URL:      art.URL,
							MimeType: mime,
						})
					}
				}
			}
		case 19:
			out.CompletenessState = int32(f.Varint)
		case 29: // is_memory_saved (1.153)
			out.MemorySaved = f.Varint != 0
		}
	}

	allowIncompleteTail := out.CompletenessState != CompletenessComplete
	strippedDisplay, followUp, elicitations, hadInteractive := extractInteractiveSuggestionsWithMode(displayText, allowIncompleteTail)
	out.FollowUp = followUp
	out.Elicitations = elicitations

	if hadInteractive {
		if cleanText != "" {
			if cleaned, ok := stripFlattenedSuggestions(cleanText, followUp, elicitations); ok {
				out.Text = cleaned
			} else {
				out.Text = strings.TrimRight(spanTagRe.ReplaceAllString(strippedDisplay, ""), " \t\r\n")
			}
		} else {
			out.Text = strings.TrimRight(spanTagRe.ReplaceAllString(strippedDisplay, ""), " \t\r\n")
		}
	} else if cleanText != "" {
		out.Text = cleanText
	} else {
		out.Text = spanTagRe.ReplaceAllString(displayText, "")
	}
	hasActionCardPlaceholder := strings.Contains(out.Text, "/action_card_content/")
	hasDispatchErrorCard := strings.Contains(out.Text, "/action_card_content/device_dispatch_error")
	if out.ConfirmationRequest == nil {
		if card := extractActionCardConfirmation(fields, hasActionCardPlaceholder); card != nil {
			out.ConfirmationRequest = card
		}
	}
	if hasActionCardPlaceholder {
		stripped := strings.TrimSpace(actionCardPlaceholderRe.ReplaceAllString(out.Text, ""))
		out.Text = stripped
		if out.ConfirmationRequest == nil {
			if hasDispatchErrorCard {
				out.ConfirmationRequest = &ToolConfirmation{
					Title:       "Device connection error",
					Description: "Could not reach the target PC for this action. Make sure the local daemon is online and connected, then try again.",
					ApproveText: "Retry",
					DenyText:    "Dismiss",
				}
			} else {
				out.ConfirmationRequest = &ToolConfirmation{
					Title:       "Action confirmation",
					ApproveText: "Allow",
					DenyText:    "Skip",
				}
			}
		}
	}
	if out.ConfirmationRequest == nil {
		out.ConfirmationRequest = detectToolConfirmation(out.Text)
	}
	return out
}

func isApproveActionLabel(s string) bool {
	switch strings.ToLower(strings.TrimSpace(s)) {
	case "allow", "approve", "confirm", "continue", "yes", "run", "grant", "enable", "connect", "retry", "ok",
		"разрешить", "подтвердить", "продолжить", "да", "выполнить", "подключить", "повторить":
		return true
	default:
		return false
	}
}

func isDenyActionLabel(s string) bool {
	switch strings.ToLower(strings.TrimSpace(s)) {
	case "cancel", "deny", "decline", "reject", "no", "stop", "skip", "dismiss", "not now",
		"отмена", "отклонить", "запретить", "нет", "пропустить", "не сейчас":
		return true
	default:
		return false
	}
}

func isDetailsSectionLabel(s string) bool {
	switch strings.ToLower(strings.TrimSpace(s)) {
	case "details", "detail", "parameters", "arguments", "command",
		"подробности", "детали", "параметры":
		return true
	default:
		return false
	}
}

func looksLikeConfirmationPayload(s string) bool {
	t := strings.TrimSpace(s)
	if len(t) < 2 {
		return false
	}
	return (strings.HasPrefix(t, "{") && strings.HasSuffix(t, "}")) ||
		(strings.HasPrefix(t, "[") && strings.HasSuffix(t, "]"))
}

func looksLikeCardIdentifier(s string) bool {
	t := strings.TrimSpace(s)
	if t == "" || strings.HasPrefix(t, "http://") || strings.HasPrefix(t, "https://") {
		return true
	}
	if strings.HasPrefix(t, "c_") || strings.HasPrefix(t, "r_") || strings.HasPrefix(t, "rc_") {
		return true
	}
	if strings.ContainsAny(t, "/\\") {
		return false
	}
	if !strings.ContainsAny(t, " \t\n") && len(t) > 16 {
		if strings.Count(t, ".") == 1 {
			if dot := strings.LastIndexByte(t, '.'); dot > 0 && len(t)-dot-1 >= 1 && len(t)-dot-1 <= 5 {
				return false
			}
		}
		allID := true
		for _, r := range t {
			if !((r >= '0' && r <= '9') || (r >= 'a' && r <= 'z') || (r >= 'A' && r <= 'Z') || r == '_' || r == '-' || r == '.' || r == ':') {
				allID = false
				break
			}
		}
		if allID {
			return true
		}
	}
	return false
}

const (
	maxConfirmationCardNodes = 256
	maxConfirmationCardBytes = 64 * 1024
)

type cardTraversalBudget struct {
	nodesLeft int
	bytesLeft int
}

func collectConfirmationCardStrings(data []byte, depth int, card *ToolConfirmation, sawDetailsLabel bool, budget *cardTraversalBudget) {
	if depth > 18 || len(data) < 2 || budget.nodesLeft <= 0 || budget.bytesLeft <= 0 {
		return
	}
	budget.nodesLeft--
	budget.bytesLeft -= len(data)
	fields, err := ParseFields(data)
	if err != nil || len(fields) == 0 {
		return
	}
	var subMsgs [][]byte
	for _, f := range fields {
		if f.WireType != WireBytes || len(f.Bytes) == 0 {
			continue
		}
		if isPrintableUTF8(f.Bytes) {
			s := strings.TrimSpace(string(f.Bytes))
			if s == "" {
				continue
			}
			if isApproveActionLabel(s) {
				if card.ApproveText == "" {
					card.ApproveText = s
				}
				continue
			}
			if isDenyActionLabel(s) {
				if card.DenyText == "" {
					card.DenyText = s
				}
				continue
			}
			if isDetailsSectionLabel(s) {
				sawDetailsLabel = true
				continue
			}
			if looksLikeConfirmationPayload(s) {
				if len(s) > len(card.Command) {
					card.Command = s
				}
				continue
			}
			if looksLikeCardIdentifier(s) {
				continue
			}
			if sawDetailsLabel && card.Command == "" && len(s) >= 4 {
				card.Command = s
				sawDetailsLabel = false
				continue
			}
			if card.Title == "" && len(s) <= 140 {
				card.Title = s
			} else if card.Description == "" && s != card.Title && len(s) <= 500 {
				card.Description = s
			}
			continue
		}
		if len(f.Bytes) >= 4 {
			subMsgs = append(subMsgs, f.Bytes)
		}
	}
	for _, sub := range subMsgs {
		if budget.nodesLeft <= 0 || budget.bytesLeft <= 0 {
			break
		}
		collectConfirmationCardStrings(sub, depth+1, card, sawDetailsLabel, budget)
	}
}
