package tools

import (
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"sync"
	"time"
)

var checklistLineRe = regexp.MustCompile(`^\s*[-*]\s+\[([ xX/])\]\s+(.+?)\s*$`)

// GoalItem represents a single checklist item from either the user or the agent.
type GoalItem struct {
	ID     string `json:"id"`
	Text   string `json:"text"`
	Status string `json:"status"` // "pending" | "in_progress" | "done"
	Source string `json:"source"` // "user" | "agent"
}

// GoalState holds the persisted goals and checklist for a single (accountID, convID) scope.
type GoalState struct {
	AccountID      string     `json:"account_id"`
	ConversationID string     `json:"conversation_id"`
	MainGoal       string     `json:"main_goal"`
	AutoContinue   bool       `json:"auto_continue"`
	GoalVerified   bool       `json:"goal_verified"`
	MaxAutoTurns   int        `json:"max_auto_turns"`
	AutoTurnsUsed  int        `json:"auto_turns_used"`
	Items          []GoalItem `json:"items"`
	UpdatedAtUnix  int64      `json:"updated_at_unix"`
}

// GoalsStore manages per-scope workspace directories, goals.json persistence,
// and bidirectional syncing with artifacts/planner/task.md.
type GoalsStore struct {
	mu      sync.Mutex
	baseDir string
}

// NewGoalsStore creates a GoalsStore backed by os.UserCacheDir()/gemini-remote/workspaces.
func NewGoalsStore() *GoalsStore {
	cacheDir, err := os.UserCacheDir()
	if err != nil || cacheDir == "" {
		cacheDir = "/tmp"
	}
	return &GoalsStore{
		baseDir: filepath.Join(cacheDir, "gemini-remote", "workspaces"),
	}
}

// NewGoalsStoreWithBaseDir creates a GoalsStore rooted at baseDir (useful in tests).
func NewGoalsStoreWithBaseDir(baseDir string) *GoalsStore {
	if strings.TrimSpace(baseDir) == "" {
		return NewGoalsStore()
	}
	return &GoalsStore{baseDir: baseDir}
}

// WorkspaceDir returns the workspace directory path for (accountID, convID).
func (gs *GoalsStore) WorkspaceDir(accountID, convID string) string {
	return filepath.Join(gs.baseDir, scopeHash(accountID, convID))
}

// EnsureWorkspaceDir creates the scope workspace dir (and artifacts/planner) if needed.
func (gs *GoalsStore) EnsureWorkspaceDir(accountID, convID string) (string, error) {
	dir := gs.WorkspaceDir(accountID, convID)
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return "", err
	}
	return dir, nil
}

// TaskMarkdownPath returns the absolute path to artifacts/planner/task.md for (accountID, convID).
func (gs *GoalsStore) TaskMarkdownPath(accountID, convID string) string {
	return filepath.Join(gs.WorkspaceDir(accountID, convID), "artifacts", "planner", "task.md")
}

var workspaceEnvTokenRe = regexp.MustCompile(`\$\{GEMINI_WORKSPACE_DIR\}|\$GEMINI_WORKSPACE_DIR\b`)

// ExpandWorkspaceEnv expands $GEMINI_WORKSPACE_DIR (at token boundary) and
// ${GEMINI_WORKSPACE_DIR} literally in a single pass without regex template expansion.
func ExpandWorkspaceEnv(rawPath, workspaceDir string) string {
	if workspaceDir == "" || rawPath == "" {
		return rawPath
	}
	return workspaceEnvTokenRe.ReplaceAllLiteralString(rawPath, workspaceDir)
}

func resolveCanonicalPath(p string) string {
	cleaned := filepath.Clean(p)
	if resolved, err := filepath.EvalSymlinks(cleaned); err == nil {
		return filepath.Clean(resolved)
	}
	dir := filepath.Dir(cleaned)
	if resolvedDir, err := filepath.EvalSymlinks(dir); err == nil {
		return filepath.Join(resolvedDir, filepath.Base(cleaned))
	}
	return cleaned
}

// IsScopePlannerTaskFile reports whether absPath is the exact artifacts/planner/task.md
// belonging to the given (accountID, convID) workspace scope (symlink-aware).
func (gs *GoalsStore) IsScopePlannerTaskFile(accountID, convID, absPath string) bool {
	if gs == nil || strings.TrimSpace(absPath) == "" {
		return false
	}
	expected := gs.TaskMarkdownPath(accountID, convID)
	cleanAbs := filepath.Clean(absPath)
	if cleanAbs == filepath.Clean(expected) {
		return true
	}
	return resolveCanonicalPath(cleanAbs) == resolveCanonicalPath(expected)
}

// IsPlannerTaskFile reports whether path refers to artifacts/planner/task.md.
func IsPlannerTaskFile(path string) bool {
	slashed := filepath.ToSlash(filepath.Clean(path))
	return slashed == "artifacts/planner/task.md" || strings.HasSuffix(slashed, "/artifacts/planner/task.md")
}

func (gs *GoalsStore) goalsPath(accountID, convID string) string {
	return filepath.Join(gs.WorkspaceDir(accountID, convID), "goals.json")
}

func newGoalItemID() string {
	var b [6]byte
	_, _ = rand.Read(b[:])
	return "g_" + hex.EncodeToString(b[:])
}

func normalizeGoalStatus(status string) string {
	switch strings.ToLower(strings.TrimSpace(status)) {
	case "in_progress", "in-progress", "active":
		return "in_progress"
	case "done", "completed", "complete":
		return "done"
	default:
		return "pending"
	}
}

func normalizeGoalSource(source string) string {
	if strings.EqualFold(strings.TrimSpace(source), "agent") {
		return "agent"
	}
	return "user"
}

func defaultGoalState(accountID, convID string) GoalState {
	return GoalState{
		AccountID:      NormalizeAccountID(accountID),
		ConversationID: strings.TrimSpace(convID),
		Items:          []GoalItem{},
	}
}

// Load reads goals.json for (accountID, convID), returning a default empty GoalState if missing.
func (gs *GoalsStore) Load(accountID, convID string) (GoalState, error) {
	gs.mu.Lock()
	defer gs.mu.Unlock()
	return gs.loadLocked(accountID, convID)
}

func (gs *GoalsStore) loadLocked(accountID, convID string) (GoalState, error) {
	acct := NormalizeAccountID(accountID)
	conv := strings.TrimSpace(convID)
	p := gs.goalsPath(acct, conv)
	data, err := os.ReadFile(p)
	if err != nil {
		if errors.Is(err, os.ErrNotExist) {
			return defaultGoalState(acct, conv), nil
		}
		return defaultGoalState(acct, conv), err
	}
	var st GoalState
	if err := json.Unmarshal(data, &st); err != nil {
		return defaultGoalState(acct, conv), err
	}
	st.AccountID = acct
	st.ConversationID = conv
	if st.Items == nil {
		st.Items = []GoalItem{}
	}
	return st, nil
}

// Save atomically persists GoalState to goals.json for its scope.
func (gs *GoalsStore) Save(state GoalState) (GoalState, error) {
	gs.mu.Lock()
	defer gs.mu.Unlock()
	return gs.saveLocked(state)
}

func (gs *GoalsStore) saveLocked(state GoalState) (GoalState, error) {
	acct := NormalizeAccountID(state.AccountID)
	conv := strings.TrimSpace(state.ConversationID)
	state.AccountID = acct
	state.ConversationID = conv
	state.UpdatedAtUnix = time.Now().Unix()

	normalized := make([]GoalItem, 0, len(state.Items))
	for _, it := range state.Items {
		text := strings.TrimSpace(it.Text)
		if text == "" {
			continue
		}
		id := strings.TrimSpace(it.ID)
		if id == "" {
			id = newGoalItemID()
		}
		normalized = append(normalized, GoalItem{
			ID:     id,
			Text:   text,
			Status: normalizeGoalStatus(it.Status),
			Source: normalizeGoalSource(it.Source),
		})
	}
	state.Items = normalized

	dir := gs.WorkspaceDir(acct, conv)
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return state, err
	}
	data, err := json.MarshalIndent(state, "", "  ")
	if err != nil {
		return state, err
	}
	return state, writeFileAtomic(filepath.Join(dir, "goals.json"), data, 0o600)
}

// SaveAndSync saves GoalState to goals.json and writes artifacts/planner/task.md.
func (gs *GoalsStore) SaveAndSync(state GoalState) (GoalState, error) {
	gs.mu.Lock()
	defer gs.mu.Unlock()
	saved, err := gs.saveLocked(state)
	if err != nil {
		return saved, err
	}
	if err := gs.syncTaskMarkdownLocked(saved); err != nil {
		return saved, err
	}
	return saved, nil
}

// SyncTaskMarkdown writes goals/checklist items back to artifacts/planner/task.md.
func (gs *GoalsStore) SyncTaskMarkdown(state GoalState) error {
	gs.mu.Lock()
	defer gs.mu.Unlock()
	return gs.syncTaskMarkdownLocked(state)
}

func (gs *GoalsStore) syncTaskMarkdownLocked(state GoalState) error {
	var sb strings.Builder
	if g := strings.TrimSpace(state.MainGoal); g != "" {
		sb.WriteString("# ")
		sb.WriteString(g)
		sb.WriteString("\n\n")
	} else {
		sb.WriteString("# Tasks\n\n")
	}
	for _, it := range state.Items {
		box := "[ ]"
		switch normalizeGoalStatus(it.Status) {
		case "in_progress":
			box = "[/]"
		case "done":
			box = "[x]"
		}
		sb.WriteString("- ")
		sb.WriteString(box)
		sb.WriteByte(' ')
		sb.WriteString(strings.TrimSpace(it.Text))
		sb.WriteByte('\n')
	}
	p := gs.TaskMarkdownPath(state.AccountID, state.ConversationID)
	if err := os.MkdirAll(filepath.Dir(p), 0o700); err != nil {
		return err
	}
	return writeFileAtomic(p, []byte(sb.String()), 0o600)
}

// ParseTaskMarkdown parses Markdown checklist items (`- [ ]`, `- [/]`, `- [x]`/`- [X]`)
// and an optional top-level `# Heading` as main goal.
func ParseTaskMarkdown(md string) (mainGoal string, items []GoalItem) {
	lines := strings.Split(md, "\n")
	for _, raw := range lines {
		trimmed := strings.TrimSpace(raw)
		if mainGoal == "" && strings.HasPrefix(trimmed, "# ") {
			mainGoal = strings.TrimSpace(strings.TrimPrefix(trimmed, "# "))
			continue
		}
		m := checklistLineRe.FindStringSubmatch(raw)
		if len(m) != 3 {
			continue
		}
		status := "pending"
		switch m[1] {
		case "/":
			status = "in_progress"
		case "x", "X":
			status = "done"
		}
		items = append(items, GoalItem{
			Text:   strings.TrimSpace(m[2]),
			Status: status,
			Source: "agent",
		})
	}
	return mainGoal, items
}

// MergeTaskMarkdown merges checklist items parsed from artifacts/planner/task.md
// into the scope's GoalState, preserving all Source: "user" items.
func (gs *GoalsStore) MergeTaskMarkdown(accountID, convID, md string) (GoalState, error) {
	gs.mu.Lock()
	defer gs.mu.Unlock()

	st, err := gs.loadLocked(accountID, convID)
	if err != nil && !errors.Is(err, os.ErrNotExist) {
		return GoalState{}, err
	}
	mdGoal, agentItems := ParseTaskMarkdown(md)
	if strings.TrimSpace(st.MainGoal) == "" && mdGoal != "" {
		st.MainGoal = mdGoal
	}

	userItems := make([]GoalItem, 0, len(st.Items))
	prevAgentByText := make(map[string]GoalItem)
	userIdxByText := make(map[string]int)
	for _, it := range st.Items {
		key := strings.ToLower(strings.TrimSpace(it.Text))
		if normalizeGoalSource(it.Source) == "user" {
			userIdxByText[key] = len(userItems)
			userItems = append(userItems, it)
		} else {
			prevAgentByText[key] = it
		}
	}

	var extraAgentItems []GoalItem
	for _, it := range agentItems {
		key := strings.ToLower(strings.TrimSpace(it.Text))
		// If the agent updated status for an existing user item (exact or prefix match),
		// apply the status update to the user item instead of dropping or duplicating it.
		if idx, exists := userIdxByText[key]; exists {
			userItems[idx].Status = it.Status
			continue
		}
		matchedUser := false
		for uKey, idx := range userIdxByText {
			if uKey != "" && strings.HasPrefix(key, uKey) {
				userItems[idx].Status = it.Status
				matchedUser = true
				break
			}
		}
		if matchedUser {
			continue
		}
		if prev, ok := prevAgentByText[key]; ok {
			it.ID = prev.ID
		} else {
			it.ID = newGoalItemID()
		}
		it.Source = "agent"
		extraAgentItems = append(extraAgentItems, it)
	}
	merged := make([]GoalItem, 0, len(userItems)+len(extraAgentItems))
	merged = append(merged, userItems...)
	merged = append(merged, extraAgentItems...)
	st.Items = merged
	return gs.saveLocked(st)
}

func writeFileAtomic(path string, data []byte, perm os.FileMode) error {
	dir := filepath.Dir(path)
	tmp, err := os.CreateTemp(dir, ".tmp-*")
	if err != nil {
		return err
	}
	tmpName := tmp.Name()
	if _, err := tmp.Write(data); err != nil {
		_ = tmp.Close()
		_ = os.Remove(tmpName)
		return err
	}
	if err := tmp.Chmod(perm); err != nil {
		_ = tmp.Close()
		_ = os.Remove(tmpName)
		return err
	}
	if err := tmp.Close(); err != nil {
		_ = os.Remove(tmpName)
		return err
	}
	if err := os.Rename(tmpName, path); err != nil {
		_ = os.Remove(tmpName)
		return err
	}
	return nil
}
