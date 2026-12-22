package tools

import (
	"path/filepath"
	"sort"
	"strings"
	"sync"
	"time"
)

const (
	diffContextLines     = 3
	maxDiffFullLines     = 4000
	maxLCSLines          = 2000
	maxDiffScopes        = 120
	maxDiffFilesPerScope = 60
)

// DiffLine represents a single line within a unified diff hunk.
type DiffLine struct {
	Kind    string `json:"kind"` // "context" | "add" | "del"
	OldLine int    `json:"old_line,omitempty"`
	NewLine int    `json:"new_line,omitempty"`
	Text    string `json:"text"`
}

// DiffHunk represents a contiguous block of changes with surrounding context.
type DiffHunk struct {
	OldStart int        `json:"old_start"`
	OldCount int        `json:"old_count"`
	NewStart int        `json:"new_start"`
	NewCount int        `json:"new_count"`
	Lines    []DiffLine `json:"lines"`
}

// FileDiffEntry holds the cumulative structured diff for a single file in a conversation.
type FileDiffEntry struct {
	Path          string     `json:"path"`
	DisplayName   string     `json:"display_name"`
	Added         int        `json:"added"`
	Removed       int        `json:"removed"`
	Hunks         []DiffHunk `json:"hunks"`
	FullLines     []string   `json:"full_lines,omitempty"`
	UpdatedAtUnix int64      `json:"updated_at_unix"`
}

type trackedFileDiff struct {
	original string
	entry    FileDiffEntry
}

// DiffTracker records cumulative per-file diffs isolated by (accountID, convID).
type DiffTracker struct {
	mu     sync.Mutex
	scopes map[scopeKey]map[string]*trackedFileDiff
}

// NewDiffTracker creates a new thread-safe DiffTracker.
func NewDiffTracker() *DiffTracker {
	return &DiffTracker{
		scopes: make(map[scopeKey]map[string]*trackedFileDiff),
	}
}

// Record records a file edit from before -> after for (accountID, convID).
// The first observed "before" snapshot is retained so repeated edits produce
// accurate cumulative diffs.
func (dt *DiffTracker) Record(accountID, convID, absPath, before, after string) {
	acct := NormalizeAccountID(accountID)
	conv := strings.TrimSpace(convID)
	sk := scopeKey{accountID: acct, convID: conv}
	cleanPath := filepath.Clean(absPath)

	dt.mu.Lock()
	defer dt.mu.Unlock()

	files, ok := dt.scopes[sk]
	if !ok {
		if len(dt.scopes) >= maxDiffScopes {
			dt.evictOldestScopeLocked()
		}
		files = make(map[string]*trackedFileDiff)
		dt.scopes[sk] = files
	}
	rec, exists := files[cleanPath]
	if !exists {
		if len(files) >= maxDiffFilesPerScope {
			evictOldestFileLocked(files)
		}
		rec = &trackedFileDiff{original: before}
		files[cleanPath] = rec
	}

	hunks, added, removed := computeUnifiedHunks(rec.original, after, diffContextLines)
	fullLines := splitTextLines(after)
	if len(fullLines) > maxDiffFullLines {
		fullLines = fullLines[:maxDiffFullLines]
	}

	rec.entry = FileDiffEntry{
		Path:          cleanPath,
		DisplayName:   filepath.Base(cleanPath),
		Added:         added,
		Removed:       removed,
		Hunks:         hunks,
		FullLines:     fullLines,
		UpdatedAtUnix: time.Now().Unix(),
	}
}

func (dt *DiffTracker) evictOldestScopeLocked() {
	var oldestKey scopeKey
	var oldestTS int64
	first := true
	for k, files := range dt.scopes {
		var latest int64
		for _, rec := range files {
			if rec.entry.UpdatedAtUnix > latest {
				latest = rec.entry.UpdatedAtUnix
			}
		}
		if first || latest < oldestTS {
			oldestKey = k
			oldestTS = latest
			first = false
		}
	}
	if !first {
		delete(dt.scopes, oldestKey)
	}
}

func evictOldestFileLocked(files map[string]*trackedFileDiff) {
	var oldestPath string
	var oldestTS int64
	first := true
	for p, rec := range files {
		if first || rec.entry.UpdatedAtUnix < oldestTS {
			oldestPath = p
			oldestTS = rec.entry.UpdatedAtUnix
			first = false
		}
	}
	if !first {
		delete(files, oldestPath)
	}
}

// Diffs returns all tracked file diffs and totals for (accountID, convID).
func (dt *DiffTracker) Diffs(accountID, convID string) ([]FileDiffEntry, int, int) {
	sk := scopeKey{accountID: NormalizeAccountID(accountID), convID: strings.TrimSpace(convID)}
	dt.mu.Lock()
	defer dt.mu.Unlock()

	files, ok := dt.scopes[sk]
	if !ok || len(files) == 0 {
		return []FileDiffEntry{}, 0, 0
	}
	out := make([]FileDiffEntry, 0, len(files))
	totalAdded := 0
	totalRemoved := 0
	for _, rec := range files {
		entry := rec.entry
		if entry.Hunks == nil {
			entry.Hunks = []DiffHunk{}
		}
		out = append(out, entry)
		totalAdded += entry.Added
		totalRemoved += entry.Removed
	}
	sort.Slice(out, func(i, j int) bool {
		if out[i].UpdatedAtUnix != out[j].UpdatedAtUnix {
			return out[i].UpdatedAtUnix > out[j].UpdatedAtUnix
		}
		return out[i].Path < out[j].Path
	})
	return out, totalAdded, totalRemoved
}

func splitTextLines(s string) []string {
	if s == "" {
		return nil
	}
	normalized := strings.ReplaceAll(s, "\r\n", "\n")
	normalized = strings.TrimSuffix(normalized, "\n")
	return strings.Split(normalized, "\n")
}

type rawDiffOp struct {
	kind    string
	oldLine int
	newLine int
	text    string
}

func computeUnifiedHunks(before, after string, ctxLines int) ([]DiffHunk, int, int) {
	a := splitTextLines(before)
	b := splitTextLines(after)
	ops := diffLineOps(a, b)
	if len(ops) == 0 {
		return []DiffHunk{}, 0, 0
	}

	added := 0
	removed := 0
	var changeIdxs []int
	for i, op := range ops {
		switch op.kind {
		case "add":
			added++
			changeIdxs = append(changeIdxs, i)
		case "del":
			removed++
			changeIdxs = append(changeIdxs, i)
		}
	}
	if len(changeIdxs) == 0 {
		return []DiffHunk{}, 0, 0
	}

	type span struct{ start, end int }
	var spans []span
	for _, idx := range changeIdxs {
		s := idx - ctxLines
		if s < 0 {
			s = 0
		}
		e := idx + ctxLines + 1
		if e > len(ops) {
			e = len(ops)
		}
		if len(spans) > 0 && s <= spans[len(spans)-1].end {
			if e > spans[len(spans)-1].end {
				spans[len(spans)-1].end = e
			}
		} else {
			spans = append(spans, span{start: s, end: e})
		}
	}

	hunks := make([]DiffHunk, 0, len(spans))
	for _, sp := range spans {
		h := DiffHunk{Lines: make([]DiffLine, 0, sp.end-sp.start)}
		oldStartSet := false
		newStartSet := false
		for i := sp.start; i < sp.end; i++ {
			op := ops[i]
			dl := DiffLine{Kind: op.kind, OldLine: op.oldLine, NewLine: op.newLine, Text: op.text}
			switch op.kind {
			case "context":
				if !oldStartSet {
					h.OldStart = op.oldLine
					oldStartSet = true
				}
				if !newStartSet {
					h.NewStart = op.newLine
					newStartSet = true
				}
				h.OldCount++
				h.NewCount++
			case "del":
				if !oldStartSet {
					h.OldStart = op.oldLine
					oldStartSet = true
				}
				h.OldCount++
			case "add":
				if !newStartSet {
					h.NewStart = op.newLine
					newStartSet = true
				}
				h.NewCount++
			}
			h.Lines = append(h.Lines, dl)
		}
		if !oldStartSet && len(h.Lines) > 0 {
			h.OldStart = 1
		}
		if !newStartSet && len(h.Lines) > 0 {
			h.NewStart = 1
		}
		hunks = append(hunks, h)
	}
	return hunks, added, removed
}

func diffLineOps(a, b []string) []rawDiffOp {
	// Trim common prefix and suffix to keep the DP matrix small and fast.
	prefix := 0
	for prefix < len(a) && prefix < len(b) && a[prefix] == b[prefix] {
		prefix++
	}
	suffix := 0
	for suffix < len(a)-prefix && suffix < len(b)-prefix && a[len(a)-1-suffix] == b[len(b)-1-suffix] {
		suffix++
	}

	midA := a[prefix : len(a)-suffix]
	midB := b[prefix : len(b)-suffix]

	var ops []rawDiffOp
	for i := 0; i < prefix; i++ {
		ops = append(ops, rawDiffOp{kind: "context", oldLine: i + 1, newLine: i + 1, text: a[i]})
	}

	if len(midA)*len(midB) <= maxLCSLines*maxLCSLines && len(midA) <= maxLCSLines && len(midB) <= maxLCSLines {
		ops = append(ops, lcsDiffOps(midA, midB, prefix, prefix)...)
	} else {
		for i, line := range midA {
			ops = append(ops, rawDiffOp{kind: "del", oldLine: prefix + i + 1, text: line})
		}
		for j, line := range midB {
			ops = append(ops, rawDiffOp{kind: "add", newLine: prefix + j + 1, text: line})
		}
	}

	for i := 0; i < suffix; i++ {
		oldIdx := len(a) - suffix + i
		newIdx := len(b) - suffix + i
		ops = append(ops, rawDiffOp{kind: "context", oldLine: oldIdx + 1, newLine: newIdx + 1, text: a[oldIdx]})
	}
	return ops
}

func lcsDiffOps(a, b []string, oldOffset, newOffset int) []rawDiffOp {
	n, m := len(a), len(b)
	if n == 0 && m == 0 {
		return nil
	}
	dp := make([][]int, n+1)
	for i := range dp {
		dp[i] = make([]int, m+1)
	}
	for i := n - 1; i >= 0; i-- {
		for j := m - 1; j >= 0; j-- {
			if a[i] == b[j] {
				dp[i][j] = dp[i+1][j+1] + 1
			} else if dp[i+1][j] >= dp[i][j+1] {
				dp[i][j] = dp[i+1][j]
			} else {
				dp[i][j] = dp[i][j+1]
			}
		}
	}
	var ops []rawDiffOp
	i, j := 0, 0
	for i < n && j < m {
		if a[i] == b[j] {
			ops = append(ops, rawDiffOp{kind: "context", oldLine: oldOffset + i + 1, newLine: newOffset + j + 1, text: a[i]})
			i++
			j++
		} else if dp[i+1][j] >= dp[i][j+1] {
			ops = append(ops, rawDiffOp{kind: "del", oldLine: oldOffset + i + 1, text: a[i]})
			i++
		} else {
			ops = append(ops, rawDiffOp{kind: "add", newLine: newOffset + j + 1, text: b[j]})
			j++
		}
	}
	for i < n {
		ops = append(ops, rawDiffOp{kind: "del", oldLine: oldOffset + i + 1, text: a[i]})
		i++
	}
	for j < m {
		ops = append(ops, rawDiffOp{kind: "add", newLine: newOffset + j + 1, text: b[j]})
		j++
	}
	return ops
}
