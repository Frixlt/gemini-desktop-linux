package localapi

import (
	"context"
	"encoding/json"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"github.com/sam/gemini-remote-linux/internal/robin"
	"os"
	"os/exec"
	"path/filepath"
	"sort"
	"strings"
	"time"
)

func (st *WorkspaceStore) saveFileLocked(name string, src any) error {
	data, err := json.MarshalIndent(src, "", "  ")
	if err != nil {
		return err
	}
	p := filepath.Join(st.dir, name)
	f, err := os.CreateTemp(st.dir, name+".*.tmp")
	if err != nil {
		return err
	}
	tmpPath := f.Name()
	if err := f.Chmod(0o600); err != nil {
		_ = f.Close()
		_ = os.Remove(tmpPath)
		return err
	}
	if _, err := f.Write(data); err != nil {
		_ = f.Close()
		_ = os.Remove(tmpPath)
		return err
	}
	if err := f.Close(); err != nil {
		_ = os.Remove(tmpPath)
		return err
	}
	if err := os.Rename(tmpPath, p); err != nil {
		_ = os.Remove(tmpPath)
		return err
	}
	return nil
}

func (st *WorkspaceStore) ListNotebooks() []Notebook {
	st.mu.Lock()
	defer st.mu.Unlock()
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
	sort.Slice(out, func(i, j int) bool {
		return out[i].UpdatedAtUnix > out[j].UpdatedAtUnix
	})
	return out
}

func (st *WorkspaceStore) UpsertNotebook(nb Notebook) (Notebook, error) {
	st.mu.Lock()
	defer st.mu.Unlock()
	prev := st.cloneNotebooksLocked()
	if strings.TrimSpace(nb.Title) == "" {
		nb.Title = "Untitled Notebook"
	}
	nb.UpdatedAtUnix = time.Now().Unix()
	if nb.ID == "" {
		nb.ID = genID("nb")
		st.notebooks = append(st.notebooks, nb)
	} else {
		updated := false
		for i := range st.notebooks {
			if st.notebooks[i].ID == nb.ID {
				st.notebooks[i] = nb
				updated = true
				break
			}
		}
		if !updated {
			st.notebooks = append(st.notebooks, nb)
		}
	}
	if err := st.saveFileLocked("notebooks.json", st.notebooks); err != nil {
		st.notebooks = prev
		return Notebook{}, err
	}
	return nb, nil
}

func (st *WorkspaceStore) DeleteNotebook(id string) error {
	st.mu.Lock()
	defer st.mu.Unlock()
	prevNotebooks := st.cloneNotebooksLocked()
	prevPrefs := st.clonePreferencesLocked()
	filtered := make([]Notebook, 0, len(st.notebooks))
	for _, nb := range st.notebooks {
		if nb.ID != id {
			filtered = append(filtered, nb)
		}
	}
	st.notebooks = filtered
	_, hadLinks := st.prefs.NotebookLinks[id]
	if hadLinks {
		delete(st.prefs.NotebookLinks, id)
	}
	if err := st.saveFileLocked("notebooks.json", st.notebooks); err != nil {
		st.notebooks = prevNotebooks
		st.prefs = prevPrefs
		return err
	}
	if hadLinks {
		if err := st.saveFileLocked("ui_prefs.json", st.prefs); err != nil {
			st.notebooks = prevNotebooks
			st.prefs = prevPrefs
			_ = st.saveFileLocked("notebooks.json", prevNotebooks)
			return err
		}
	}
	return nil
}

func (st *WorkspaceStore) ListSchedules() []ScheduledTask {
	st.mu.Lock()
	defer st.mu.Unlock()
	out := make([]ScheduledTask, len(st.schedules))
	copy(out, st.schedules)
	sort.Slice(out, func(i, j int) bool {
		return out[i].CreatedAtUnix > out[j].CreatedAtUnix
	})
	return out
}

func (st *WorkspaceStore) CreateSchedule(task ScheduledTask) (ScheduledTask, error) {
	st.mu.Lock()
	defer st.mu.Unlock()
	prev := append([]ScheduledTask(nil), st.schedules...)
	if strings.TrimSpace(task.Title) == "" {
		task.Title = "Scheduled Task"
	}
	if task.ScheduleType == "" {
		task.ScheduleType = "daily"
	}
	if task.TimeOfDay == "" {
		task.TimeOfDay = "09:00"
	}
	task.ID = genID("sch")
	task.Enabled = true
	task.CreatedAtUnix = time.Now().Unix()
	st.schedules = append(st.schedules, task)
	if err := st.saveFileLocked("schedules.json", st.schedules); err != nil {
		st.schedules = prev
		return ScheduledTask{}, err
	}
	return task, nil
}

func (st *WorkspaceStore) SetScheduleEnabled(id string, enabled bool) (*ScheduledTask, error) {
	st.mu.Lock()
	defer st.mu.Unlock()
	for i := range st.schedules {
		if st.schedules[i].ID == id {
			prev := st.schedules[i]
			st.schedules[i].Enabled = enabled
			t := st.schedules[i]
			if err := st.saveFileLocked("schedules.json", st.schedules); err != nil {
				st.schedules[i] = prev
				return nil, err
			}
			return &t, nil
		}
	}
	return nil, fmt.Errorf("scheduled task not found: %s", id)
}

func (st *WorkspaceStore) DeleteSchedule(id string) error {
	st.mu.Lock()
	defer st.mu.Unlock()
	prev := append([]ScheduledTask(nil), st.schedules...)
	filtered := make([]ScheduledTask, 0, len(st.schedules))
	for _, s := range st.schedules {
		if s.ID != id {
			filtered = append(filtered, s)
		}
	}
	st.schedules = filtered
	if err := st.saveFileLocked("schedules.json", st.schedules); err != nil {
		st.schedules = prev
		return err
	}
	return nil
}

func (st *WorkspaceStore) GetSchedule(id string) (*ScheduledTask, bool) {
	st.mu.Lock()
	defer st.mu.Unlock()
	for i := range st.schedules {
		if st.schedules[i].ID == id {
			t := st.schedules[i]
			return &t, true
		}
	}
	return nil, false
}

func (st *WorkspaceStore) RecordScheduleRun(id, convID, status, excerpt string, disableAfter bool) {
	st.mu.Lock()
	defer st.mu.Unlock()
	for i := range st.schedules {
		if st.schedules[i].ID == id {
			prev := st.schedules[i]
			st.schedules[i].LastRunUnix = time.Now().Unix()
			if convID != "" {
				st.schedules[i].LastConversationID = convID
			}
			st.schedules[i].LastStatus = status
			if len([]rune(excerpt)) > 160 {
				excerpt = string([]rune(excerpt)[:160]) + "…"
			}
			st.schedules[i].LastExcerpt = excerpt
			if disableAfter {
				st.schedules[i].Enabled = false
			}
			if err := st.saveFileLocked("schedules.json", st.schedules); err != nil {
				st.schedules[i] = prev
			}
			return
		}
	}
}

func (st *WorkspaceStore) ListLibrary() []LibraryEntry {
	st.mu.Lock()
	defer st.mu.Unlock()
	out := make([]LibraryEntry, len(st.library))
	copy(out, st.library)
	sort.Slice(out, func(i, j int) bool {
		return out[i].CreatedAtUnix > out[j].CreatedAtUnix
	})
	return out
}

func (st *WorkspaceStore) AddLibraryEntry(entry LibraryEntry) {
	st.AddLibraryEntries([]LibraryEntry{entry})
}

// AddLibraryEntries batch-saves multiple library entries with a single lock and file write.
func (st *WorkspaceStore) AddLibraryEntries(entries []LibraryEntry) {
	if len(entries) == 0 {
		return
	}
	st.mu.Lock()
	defer st.mu.Unlock()
	prev := append([]LibraryEntry(nil), st.library...)
	now := time.Now().Unix()
	for _, entry := range entries {
		if entry.ID == "" {
			entry.ID = genID("lib")
		}
		if entry.CreatedAtUnix == 0 {
			entry.CreatedAtUnix = now
		}
		st.library = append(st.library, entry)
	}
	if len(st.library) > 200 {
		st.library = st.library[len(st.library)-200:]
	}
	if err := st.saveFileLocked("library.json", st.library); err != nil {
		st.library = prev
	}
}

func (st *WorkspaceStore) finishScheduleRun(id string) {
	st.mu.Lock()
	delete(st.runningScheds, id)
	st.mu.Unlock()
}

// RunScheduler checks every 30 seconds while the daemon is running and executes due scheduled tasks.
func (st *WorkspaceStore) RunScheduler(ctx context.Context, robinCli *robin.Client) {
	if robinCli == nil {
		return
	}
	ticker := time.NewTicker(30 * time.Second)
	defer ticker.Stop()

	for {
		select {
		case <-ctx.Done():
			return
		case now := <-ticker.C:
			due := st.collectDueSchedules(now)
			for _, task := range due {
				t := task
				go func() {
					defer st.finishScheduleRun(t.ID)
					runCtx, cancel := context.WithTimeout(ctx, 2*time.Minute)
					defer cancel()
					final, err := robinCli.StreamQuery(runCtx, proto.ChatQueryParams{
						Text: t.Prompt,
					}, nil)
					if err != nil {
						st.RecordScheduleRun(t.ID, "", "Error: "+err.Error(), "", false)
						notifyDesktopLocal(localizeLocalText("Gemini Schedule Error", "Gemini: ошибка задачи", "Gemini Schedule Error"), t.Title)
						return
					}
					st.RecordScheduleRun(t.ID, final.ConversationID, "Completed", final.Text, t.ScheduleType == "once")
					notifyDesktopLocal(localizeLocalText("Gemini Schedule Completed", "Gemini: задача выполнена", "Gemini Schedule Completed"), t.Title)
				}()
			}
		}
	}
}

func localizeLocalText(ko, ru, en string) string {
	for _, k := range []string{"LC_ALL", "LC_MESSAGES", "LANG"} {
		if v := strings.TrimSpace(os.Getenv(k)); v != "" && !strings.EqualFold(v, "C") && !strings.EqualFold(v, "POSIX") {
			lower := strings.ToLower(v)
			if strings.HasPrefix(lower, "ru") {
				return ru
			}
			if strings.HasPrefix(lower, "ko") {
				return ko
			}
			return en
		}
	}
	return en
}

func notifyDesktopLocal(title, body string) {
	if os.Getenv("GEMINI_DISABLE_NOTIFICATIONS") == "1" {
		return
	}
	bin, err := exec.LookPath("notify-send")
	if err != nil {
		return
	}
	go func() {
		ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
		defer cancel()
		_ = exec.CommandContext(ctx, bin, "--app-name=Gemini", title, body).Run()
	}()
}

func (st *WorkspaceStore) collectDueSchedules(now time.Time) []ScheduledTask {
	st.mu.Lock()
	defer st.mu.Unlock()
	if st.runningScheds == nil {
		st.runningScheds = make(map[string]bool)
	}
	hhmm := now.Format("15:04")
	var due []ScheduledTask
	for _, s := range st.schedules {
		if !s.Enabled || strings.TrimSpace(s.Prompt) == "" || st.runningScheds[s.ID] {
			continue
		}
		last := time.Unix(s.LastRunUnix, 0)
		matched := false
		switch s.ScheduleType {
		case "hourly":
			matched = now.Sub(last) >= 59*time.Minute
		case "weekly":
			matched = s.TimeOfDay == hhmm && now.Sub(last) >= 6*24*time.Hour
		case "once":
			matched = s.LastRunUnix == 0 && s.TimeOfDay == hhmm
		default: // daily
			matched = s.TimeOfDay == hhmm && (s.LastRunUnix == 0 || last.Format("2006-01-02") != now.Format("2006-01-02"))
		}
		if matched {
			st.runningScheds[s.ID] = true
			due = append(due, s)
		}
	}
	return due
}
