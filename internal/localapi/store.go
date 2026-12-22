package localapi

import (
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"math"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"
)

// Notebook groups user sources and notes for conversing with Gemini.
type Notebook struct {
	ID              string   `json:"id"`
	Title           string   `json:"title"`
	Emoji           string   `json:"emoji,omitempty"`
	Description     string   `json:"description,omitempty"`
	Sources         []string `json:"sources,omitempty"`
	Notes           string   `json:"notes,omitempty"`
	SourceCount     int      `json:"source_count,omitempty"`
	IsRemote        bool     `json:"is_remote,omitempty"`
	ConversationIDs []string `json:"conversation_ids,omitempty"`
	UpdatedAtUnix   int64    `json:"updated_at_unix"`
}

// ScheduledTask is a scheduled prompt task that runs automatically at a specified time or cadence.
type ScheduledTask struct {
	ID                 string `json:"id"`
	Title              string `json:"title"`
	Prompt             string `json:"prompt"`
	ScheduleType       string `json:"schedule_type"` // daily, weekly, hourly, once
	TimeOfDay          string `json:"time_of_day"`   // HH:MM
	ScheduleDesc       string `json:"schedule_desc,omitempty"`
	IsRemote           bool   `json:"is_remote,omitempty"`
	Enabled            bool   `json:"enabled"`
	LastRunUnix        int64  `json:"last_run_unix,omitempty"`
	LastConversationID string `json:"last_conversation_id,omitempty"`
	LastStatus         string `json:"last_status,omitempty"`
	LastExcerpt        string `json:"last_excerpt,omitempty"`
	CreatedAtUnix      int64  `json:"created_at_unix"`
}

// LibraryEntry represents a document (Canvas), image, or attachment saved in the library tab.
type LibraryEntry struct {
	ID             string `json:"id"`
	Kind           string `json:"kind"` // document, image, file, prompt, audio
	Title          string `json:"title"`
	Path           string `json:"path,omitempty"`
	URL            string `json:"url,omitempty"`
	Preview        string `json:"preview,omitempty"`
	ContentPreview string `json:"content_preview,omitempty"`
	IsRemote       bool   `json:"is_remote,omitempty"`
	ConversationID string `json:"conversation_id,omitempty"`
	CreatedAtUnix  int64  `json:"created_at_unix"`
}

const (
	// SidebarMinWidth and SidebarMaxWidth define the allowed UI sidebar width range in pixels.
	SidebarMinWidth = 220
	SidebarMaxWidth = 480
)

// UIPreferences holds persistent app preferences (model, thinking level, theme, language, personal intelligence, instructions, close-to-tray, sidebar width, etc.).
type SubagentMeta struct {
	ParentID string `json:"parent_id,omitempty"`
	Role     string `json:"role,omitempty"`
	Wave     string `json:"wave,omitempty"`
	Status   string `json:"status,omitempty"` // running, completed, failed, cancelled
	IsMCP    bool   `json:"is_mcp,omitempty"`
}

type UIPreferences struct {
	SelectedModelID      string `json:"selected_model_id,omitempty"`
	ThinkingLevel        int32  `json:"thinking_level"`       // 0: auto, 1: low, 4: medium, 2: high
	ThemeMode            string `json:"theme_mode,omitempty"` // system, light, dark
	Language             string `json:"language,omitempty"`   // system, ko, en, ja, zh
	PersonalIntelligence bool   `json:"personal_intelligence"`
	CustomInstructions   string `json:"custom_instructions,omitempty"`
	CloseToTray          *bool  `json:"close_to_tray,omitempty"`
	StartInTaskMode      bool   `json:"start_in_task_mode"`
	SidebarWidth         int    `json:"sidebar_width,omitempty"` // 0 uses the UI default (284px)
	// Quick bar model and thinking level for normal mode; falls back to main app selection when unset.
	QuickModelID             string                  `json:"quick_model_id,omitempty"`
	QuickThinkingLevel       *int32                  `json:"quick_thinking_level,omitempty"`
	SubagentFolderMode       bool                    `json:"subagent_folder_mode,omitempty"`
	AutoApproveConfirmations bool                    `json:"auto_approve_confirmations,omitempty"`
	AutoBindSubagentsToPC    bool                    `json:"auto_bind_subagents_to_pc,omitempty"`
	UnreadOverrides          map[string]bool         `json:"unread_overrides,omitempty"`
	SubagentParents          map[string]string       `json:"subagent_parents,omitempty"`
	SubagentMeta             map[string]SubagentMeta `json:"subagent_meta,omitempty"`
	NotebookLinks            map[string][]string     `json:"notebook_links,omitempty"`
}

// WorkspaceStore persists notebooks, scheduled tasks, library entries, and UI settings under ~/.config/gemini-remote/.
type WorkspaceStore struct {
	mu            sync.Mutex
	dir           string
	notebooks     []Notebook
	schedules     []ScheduledTask
	library       []LibraryEntry
	prefs         UIPreferences
	runningScheds map[string]bool
}

func newWorkspaceStore() *WorkspaceStore {
	dir, err := config.ConfigDir()
	if err != nil || dir == "" {
		home, _ := os.UserHomeDir()
		dir = filepath.Join(home, ".config", "gemini-remote")
	}
	_ = os.MkdirAll(dir, 0o700)
	st := &WorkspaceStore{
		dir:           dir,
		runningScheds: make(map[string]bool),
	}
	st.load()
	return st
}

func genID(prefix string) string {
	var b [6]byte
	_, _ = rand.Read(b[:])
	return prefix + "_" + hex.EncodeToString(b[:])
}

func (st *WorkspaceStore) load() {
	readJSON := func(name string, dst any) {
		p := filepath.Join(st.dir, name)
		data, err := os.ReadFile(p)
		if err == nil {
			_ = json.Unmarshal(data, dst)
		}
	}
	readJSON("notebooks.json", &st.notebooks)
	readJSON("schedules.json", &st.schedules)
	readJSON("library.json", &st.library)

	hasThinkingLevel := false
	if data, err := os.ReadFile(filepath.Join(st.dir, "ui_prefs.json")); err == nil {
		if err := json.Unmarshal(data, &st.prefs); err == nil {
			var rawKeys map[string]json.RawMessage
			if err := json.Unmarshal(data, &rawKeys); err == nil {
				if rawVal, exists := rawKeys["thinking_level"]; exists && strings.TrimSpace(string(rawVal)) != "null" {
					hasThinkingLevel = true
				}
			}
		}
	}
	if st.prefs.ThemeMode == "" {
		st.prefs.ThemeMode = "system"
	}
	if st.prefs.Language == "" {
		st.prefs.Language = "system"
	}
	if !hasThinkingLevel {
		st.prefs.ThinkingLevel = proto.ThinkingLevelMedium
	}
	if st.prefs.CloseToTray == nil {
		defaultTray := true
		st.prefs.CloseToTray = &defaultTray
	}
	if st.prefs.UnreadOverrides == nil {
		st.prefs.UnreadOverrides = map[string]bool{}
	}
	if st.prefs.SubagentParents == nil {
		st.prefs.SubagentParents = map[string]string{}
	}
	if st.prefs.SubagentMeta == nil {
		st.prefs.SubagentMeta = map[string]SubagentMeta{}
	}
	if st.prefs.NotebookLinks == nil {
		st.prefs.NotebookLinks = map[string][]string{}
	}
}

func (st *WorkspaceStore) clonePreferencesLocked() UIPreferences {
	cp := st.prefs
	if st.prefs.CloseToTray != nil {
		v := *st.prefs.CloseToTray
		cp.CloseToTray = &v
	}
	if st.prefs.QuickThinkingLevel != nil {
		v := *st.prefs.QuickThinkingLevel
		cp.QuickThinkingLevel = &v
	}
	cp.UnreadOverrides = make(map[string]bool, len(st.prefs.UnreadOverrides))
	for k, v := range st.prefs.UnreadOverrides {
		cp.UnreadOverrides[k] = v
	}
	cp.SubagentParents = make(map[string]string, len(st.prefs.SubagentParents))
	for k, v := range st.prefs.SubagentParents {
		cp.SubagentParents[k] = v
	}
	cp.SubagentMeta = make(map[string]SubagentMeta, len(st.prefs.SubagentMeta))
	for k, v := range st.prefs.SubagentMeta {
		cp.SubagentMeta[k] = v
	}
	cp.NotebookLinks = make(map[string][]string, len(st.prefs.NotebookLinks))
	for k, v := range st.prefs.NotebookLinks {
		list := make([]string, len(v))
		copy(list, v)
		cp.NotebookLinks[k] = list
	}
	return cp
}

func (st *WorkspaceStore) GetPreferences() UIPreferences {
	st.mu.Lock()
	defer st.mu.Unlock()
	return st.clonePreferencesLocked()
}

func (st *WorkspaceStore) PatchPreferences(patch map[string]any) (UIPreferences, error) {
	st.mu.Lock()
	defer st.mu.Unlock()
	prev := st.clonePreferencesLocked()
	if v, ok := patch["selected_model_id"].(string); ok {
		st.prefs.SelectedModelID = strings.TrimSpace(v)
	}
	if v, ok := patch["thinking_level"].(float64); ok {
		st.prefs.ThinkingLevel = int32(v)
	}
	if v, ok := patch["quick_model_id"].(string); ok {
		st.prefs.QuickModelID = strings.TrimSpace(v)
	}
	if v, ok := patch["quick_thinking_level"].(float64); ok {
		level := int32(v)
		st.prefs.QuickThinkingLevel = &level
	}
	if v, ok := patch["theme_mode"].(string); ok {
		switch v {
		case "system", "light", "dark":
			st.prefs.ThemeMode = v
		}
	}
	if v, ok := patch["language"].(string); ok {
		switch v {
		case "system", "ru", "ko", "en", "ja", "zh":
			st.prefs.Language = v
		}
	}
	if v, ok := patch["personal_intelligence"].(bool); ok {
		st.prefs.PersonalIntelligence = v
	}
	if v, ok := patch["custom_instructions"].(string); ok {
		st.prefs.CustomInstructions = v
	}
	if v, ok := patch["close_to_tray"].(bool); ok {
		b := v
		st.prefs.CloseToTray = &b
	}
	if v, ok := patch["start_in_task_mode"].(bool); ok {
		st.prefs.StartInTaskMode = v
	}
	if v, ok := patch["sidebar_width"].(float64); ok && !math.IsNaN(v) && !math.IsInf(v, 0) {
		w := int(math.Round(v))
		if w <= 0 {
			st.prefs.SidebarWidth = 0
		} else {
			if w < SidebarMinWidth {
				w = SidebarMinWidth
			} else if w > SidebarMaxWidth {
				w = SidebarMaxWidth
			}
			st.prefs.SidebarWidth = w
		}
	}
	if v, ok := patch["subagent_folder_mode"].(bool); ok {
		st.prefs.SubagentFolderMode = v
	}
	if v, ok := patch["auto_approve_confirmations"].(bool); ok {
		st.prefs.AutoApproveConfirmations = v
	}
	if v, ok := patch["auto_bind_subagents_to_pc"].(bool); ok {
		st.prefs.AutoBindSubagentsToPC = v
	}
	if err := st.saveFileLocked("ui_prefs.json", st.prefs); err != nil {
		st.prefs = prev
		return st.clonePreferencesLocked(), err
	}
	return st.clonePreferencesLocked(), nil
}

func (st *WorkspaceStore) SetUnreadOverride(convID string, unread bool) error {
	st.mu.Lock()
	defer st.mu.Unlock()
	prev := st.clonePreferencesLocked()
	if st.prefs.UnreadOverrides == nil {
		st.prefs.UnreadOverrides = map[string]bool{}
	}
	st.prefs.UnreadOverrides[convID] = unread
	if err := st.saveFileLocked("ui_prefs.json", st.prefs); err != nil {
		st.prefs = prev
		return err
	}
	return nil
}

func (st *WorkspaceStore) SetSubagentParent(childID, parentID string) error {
	childID = strings.TrimSpace(childID)
	parentID = strings.TrimSpace(parentID)
	if childID == "" || parentID == "" || childID == parentID {
		return nil
	}
	st.mu.Lock()
	defer st.mu.Unlock()
	prev := st.clonePreferencesLocked()
	if st.prefs.SubagentParents == nil {
		st.prefs.SubagentParents = map[string]string{}
	}
	if st.prefs.SubagentParents[childID] == parentID {
		return nil
	}
	st.prefs.SubagentParents[childID] = parentID
	if err := st.saveFileLocked("ui_prefs.json", st.prefs); err != nil {
		st.prefs = prev
		return err
	}
	return nil
}

func (st *WorkspaceStore) UpsertSubagentMeta(childID string, meta SubagentMeta) error {
	childID = strings.TrimSpace(childID)
	if childID == "" {
		return nil
	}
	meta.ParentID = strings.TrimSpace(meta.ParentID)
	meta.Role = strings.TrimSpace(meta.Role)
	meta.Wave = strings.TrimSpace(meta.Wave)
	meta.Status = strings.TrimSpace(meta.Status)
	st.mu.Lock()
	defer st.mu.Unlock()
	prev := st.clonePreferencesLocked()
	if st.prefs.SubagentMeta == nil {
		st.prefs.SubagentMeta = map[string]SubagentMeta{}
	}
	cur := st.prefs.SubagentMeta[childID]
	if meta.ParentID != "" && meta.ParentID != childID {
		cur.ParentID = meta.ParentID
		if st.prefs.SubagentParents == nil {
			st.prefs.SubagentParents = map[string]string{}
		}
		st.prefs.SubagentParents[childID] = meta.ParentID
	}
	if meta.Role != "" {
		cur.Role = meta.Role
	}
	if meta.Wave != "" {
		cur.Wave = meta.Wave
	}
	if meta.Status != "" {
		cur.Status = meta.Status
	}
	if meta.IsMCP {
		cur.IsMCP = true
	}
	st.prefs.SubagentMeta[childID] = cur
	if err := st.saveFileLocked("ui_prefs.json", st.prefs); err != nil {
		st.prefs = prev
		return err
	}
	return nil
}

func (st *WorkspaceStore) cloneNotebooksLocked() []Notebook {
	out := make([]Notebook, len(st.notebooks))
	for i, nb := range st.notebooks {
		cp := nb
		if nb.Sources != nil {
			cp.Sources = append([]string(nil), nb.Sources...)
		}
		if nb.ConversationIDs != nil {
			cp.ConversationIDs = append([]string(nil), nb.ConversationIDs...)
		}
		out[i] = cp
	}
	return out
}

func (st *WorkspaceStore) AddConversationToNotebook(notebookID, convID string) error {
	st.mu.Lock()
	defer st.mu.Unlock()
	existing := st.prefs.NotebookLinks[notebookID]
	for _, id := range existing {
		if id == convID {
			return nil
		}
	}
	prevPrefs := st.clonePreferencesLocked()
	prevNotebooks := st.cloneNotebooksLocked()
	if st.prefs.NotebookLinks == nil {
		st.prefs.NotebookLinks = map[string][]string{}
	}
	st.prefs.NotebookLinks[notebookID] = append(existing, convID)
	nbUpdated := false
	for i := range st.notebooks {
		if st.notebooks[i].ID == notebookID {
			st.notebooks[i].ConversationIDs = append(st.notebooks[i].ConversationIDs, convID)
			st.notebooks[i].UpdatedAtUnix = time.Now().Unix()
			nbUpdated = true
			break
		}
	}
	if err := st.saveFileLocked("ui_prefs.json", st.prefs); err != nil {
		st.prefs = prevPrefs
		st.notebooks = prevNotebooks
		return err
	}
	if nbUpdated {
		if err := st.saveFileLocked("notebooks.json", st.notebooks); err != nil {
			st.prefs = prevPrefs
			st.notebooks = prevNotebooks
			_ = st.saveFileLocked("ui_prefs.json", prevPrefs)
			return err
		}
	}
	return nil
}
