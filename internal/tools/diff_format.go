package tools

import (
	"fmt"
	"strings"
)

const maxUnifiedDiffRunes = 6000

// editSnippet represents a single replaced block within a file.
type editSnippet struct {
	Old       string
	New       string
	StartLine int
	EndLine   int
}

// computeEditSnippet builds an editSnippet with 1-based line numbers computed from text before replacing oldStr.
func computeEditSnippet(text, oldStr, newStr string) editSnippet {
	startLine := 1
	if idx := strings.Index(text, oldStr); idx >= 0 {
		startLine = 1 + strings.Count(text[:idx], "\n")
	}
	oldLineCount := countLines(oldStr)
	endLine := startLine + oldLineCount - 1
	if endLine < startLine {
		endLine = startLine
	}
	return editSnippet{
		Old:       oldStr,
		New:       newStr,
		StartLine: startLine,
		EndLine:   endLine,
	}
}

func countLines(s string) int {
	if s == "" {
		return 0
	}
	n := strings.Count(s, "\n")
	if !strings.HasSuffix(s, "\n") {
		n++
	}
	return n
}

func splitDiffLines(s string) []string {
	if s == "" {
		return nil
	}
	normalized := strings.TrimSuffix(s, "\n")
	return strings.Split(normalized, "\n")
}

// formatUnifiedEditDiff formats one or more edits into a compact unified diff snippet
// bounded to maxUnifiedDiffRunes runes.
func formatUnifiedEditDiff(edits []editSnippet) string {
	if len(edits) == 0 {
		return ""
	}
	var sb strings.Builder
	for i, ed := range edits {
		if i > 0 {
			sb.WriteByte('\n')
		}
		start := ed.StartLine
		if start <= 0 {
			start = 1
		}
		end := ed.EndLine
		if end < start {
			oldCount := countLines(ed.Old)
			if oldCount > 0 {
				end = start + oldCount - 1
			} else {
				end = start
			}
		}
		fmt.Fprintf(&sb, "@@ L%d-L%d @@\n", start, end)
		for _, line := range splitDiffLines(ed.Old) {
			sb.WriteString("- ")
			sb.WriteString(line)
			sb.WriteByte('\n')
		}
		for _, line := range splitDiffLines(ed.New) {
			sb.WriteString("+ ")
			sb.WriteString(line)
			sb.WriteByte('\n')
		}
	}
	out := strings.TrimRight(sb.String(), "\n")
	return truncateDiffRunes(out, maxUnifiedDiffRunes)
}

func truncateDiffRunes(s string, maxRunes int) string {
	if maxRunes <= 0 {
		return ""
	}
	r := []rune(s)
	if len(r) <= maxRunes {
		return s
	}
	return string(r[:maxRunes-1]) + "…"
}
