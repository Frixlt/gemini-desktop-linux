package tools

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"sync"
	"time"
)

const (
	maxTaskLines         = 4000
	maxCompletedPerScope = 60
	maxTaskScopes        = 200
)

type taskScopeKey struct{}

type taskScope struct {
	accountID string
	convID    string
}

// NormalizeAccountID returns a safe, non-empty account identifier.
func NormalizeAccountID(accountID string) string {
	s := strings.TrimSpace(accountID)
	if s == "" {
		return "default"
	}
	return s
}

// WithTaskScope attaches (accountID, convID) isolation metadata to ctx.
func WithTaskScope(ctx context.Context, accountID, convID string) context.Context {
	if ctx == nil {
		ctx = context.Background()
	}
	return context.WithValue(ctx, taskScopeKey{}, taskScope{
		accountID: NormalizeAccountID(accountID),
		convID:    strings.TrimSpace(convID),
	})
}

// TaskScopeFromContext extracts (accountID, convID) from ctx.
func TaskScopeFromContext(ctx context.Context) (accountID, convID string) {
	if ctx == nil {
		return "default", ""
	}
	if sc, ok := ctx.Value(taskScopeKey{}).(taskScope); ok {
		return NormalizeAccountID(sc.accountID), sc.convID
	}
	return "default", ""
}

// scopeHash returns a deterministic, filesystem-safe hash for (accountID, convID).
func scopeHash(accountID, convID string) string {
	h := sha256.New()
	h.Write([]byte(NormalizeAccountID(accountID)))
	h.Write([]byte{0})
	h.Write([]byte(strings.TrimSpace(convID)))
	return hex.EncodeToString(h.Sum(nil))[:24]
}

// TaskInfo describes a running or completed background command/MCP task.
type TaskInfo struct {
	ID             string `json:"id"`
	AccountID      string `json:"account_id"`
	ConversationID string `json:"conversation_id"`
	Title          string `json:"title"`
	Command        string `json:"command"`
	ToolName       string `json:"tool_name"`
	Status         string `json:"status"` // "running", "done", "failed", "killed"
	StartedAtUnix  int64  `json:"started_at_unix"`
	FinishedAtUnix int64  `json:"finished_at_unix,omitempty"`
	ExitCode       int    `json:"exit_code"`
	LineCount      int    `json:"line_count"`
}

type lineRingBuffer struct {
	lines []string
	start int
	count int
	cap   int
	total int
}

func newLineRingBuffer(capacity int) *lineRingBuffer {
	if capacity <= 0 {
		capacity = maxTaskLines
	}
	return &lineRingBuffer{cap: capacity}
}

func (r *lineRingBuffer) appendLine(line string) {
	r.total++
	if len(r.lines) < r.cap {
		r.lines = append(r.lines, line)
		r.count = len(r.lines)
		return
	}
	r.lines[r.start] = line
	r.start = (r.start + 1) % r.cap
}

func (r *lineRingBuffer) snapshot() []string {
	if r.count == 0 {
		return []string{}
	}
	out := make([]string, r.count)
	for i := 0; i < r.count; i++ {
		out[i] = r.lines[(r.start+i)%len(r.lines)]
	}
	return out
}

type taskEntry struct {
	info            TaskInfo
	buf             *lineRingBuffer
	cancelFn        func()
	cancelRequested bool
}

type scopeKey struct {
	accountID string
	convID    string
}

type scopeBucket struct {
	tasks    map[string]*taskEntry
	order    []string
	lastUsed time.Time
}

// TaskRegistry tracks live background tasks and ring-buffered output per (accountID, convID).
type TaskRegistry struct {
	mu      sync.Mutex
	scopes  map[scopeKey]*scopeBucket
	byID    map[string]*taskEntry
	maxDone int
	maxScp  int
}

// NewTaskRegistry creates a new thread-safe TaskRegistry.
func NewTaskRegistry() *TaskRegistry {
	return &TaskRegistry{
		scopes:  make(map[scopeKey]*scopeBucket),
		byID:    make(map[string]*taskEntry),
		maxDone: maxCompletedPerScope,
		maxScp:  maxTaskScopes,
	}
}

func makeTaskTitle(explanation, command, toolName string) string {
	if s := strings.TrimSpace(explanation); s != "" {
		return truncateStr(s, 120)
	}
	if s := strings.TrimSpace(command); s != "" {
		firstLine := s
		if idx := strings.IndexByte(s, '\n'); idx >= 0 {
			firstLine = s[:idx]
		}
		return truncateStr(strings.TrimSpace(firstLine), 120)
	}
	if s := strings.TrimSpace(toolName); s != "" {
		return s
	}
	return "task"
}

// StartTask registers a new running task in (accountID, convID) and returns its initial TaskInfo.
func (tr *TaskRegistry) StartTask(accountID, convID, title, command, toolName string, cancelFn func()) TaskInfo {
	acct := NormalizeAccountID(accountID)
	conv := strings.TrimSpace(convID)
	sk := scopeKey{accountID: acct, convID: conv}
	now := time.Now()

	id := newShortID()
	info := TaskInfo{
		ID:             id,
		AccountID:      acct,
		ConversationID: conv,
		Title:          makeTaskTitle(title, command, toolName),
		Command:        command,
		ToolName:       toolName,
		Status:         "running",
		StartedAtUnix:  now.Unix(),
	}
	entry := &taskEntry{
		info:     info,
		buf:      newLineRingBuffer(maxTaskLines),
		cancelFn: cancelFn,
	}

	tr.mu.Lock()
	defer tr.mu.Unlock()

	bucket, ok := tr.scopes[sk]
	if !ok {
		tr.evictScopesLocked()
		bucket = &scopeBucket{tasks: make(map[string]*taskEntry)}
		tr.scopes[sk] = bucket
	}
	bucket.lastUsed = now
	bucket.tasks[id] = entry
	bucket.order = append(bucket.order, id)
	tr.byID[id] = entry
	return info
}

// SetCancelFn updates the cancellation callback for an already-started task.
func (tr *TaskRegistry) SetCancelFn(taskID string, fn func()) {
	tr.mu.Lock()
	defer tr.mu.Unlock()
	if entry, ok := tr.byID[taskID]; ok && entry.info.Status == "running" {
		entry.cancelFn = fn
	}
}

// AppendLine pushes a single output line into the task's ring buffer.
func (tr *TaskRegistry) AppendLine(taskID, line string) {
	tr.mu.Lock()
	defer tr.mu.Unlock()
	entry, ok := tr.byID[taskID]
	if !ok {
		return
	}
	entry.buf.appendLine(line)
	entry.info.LineCount = entry.buf.total
}

// WasCanceled reports whether CancelTask was requested for taskID.
func (tr *TaskRegistry) WasCanceled(taskID string) bool {
	tr.mu.Lock()
	defer tr.mu.Unlock()
	entry, ok := tr.byID[taskID]
	return ok && entry.cancelRequested
}

// FinishTask transitions a running task to done, failed, or killed.
func (tr *TaskRegistry) FinishTask(taskID, status string, exitCode int) {
	tr.mu.Lock()
	defer tr.mu.Unlock()
	entry, ok := tr.byID[taskID]
	if !ok {
		return
	}
	if entry.cancelRequested {
		status = "killed"
	} else if status != "done" && status != "failed" && status != "killed" {
		if exitCode == 0 {
			status = "done"
		} else {
			status = "failed"
		}
	}
	entry.info.Status = status
	entry.info.ExitCode = exitCode
	entry.info.FinishedAtUnix = time.Now().Unix()
	entry.cancelFn = nil

	sk := scopeKey{accountID: entry.info.AccountID, convID: entry.info.ConversationID}
	if bucket, exists := tr.scopes[sk]; exists {
		bucket.lastUsed = time.Now()
		tr.pruneCompletedLocked(bucket)
	}
}

// CancelTask kills a running task by ID regardless of account scope.
func (tr *TaskRegistry) CancelTask(taskID string) bool {
	return tr.cancelInternal("", taskID)
}

// CancelTaskForAccount kills a running task only if it belongs to accountID.
func (tr *TaskRegistry) CancelTaskForAccount(accountID, taskID string) bool {
	return tr.cancelInternal(NormalizeAccountID(accountID), taskID)
}

func (tr *TaskRegistry) cancelInternal(accountID, taskID string) bool {
	tr.mu.Lock()
	entry, ok := tr.byID[taskID]
	if !ok {
		tr.mu.Unlock()
		return false
	}
	if accountID != "" && entry.info.AccountID != accountID {
		tr.mu.Unlock()
		return false
	}
	entry.cancelRequested = true
	cancelFn := entry.cancelFn
	entry.cancelFn = nil
	if entry.info.Status == "running" {
		entry.info.Status = "killed"
		entry.info.FinishedAtUnix = time.Now().Unix()
	}
	tr.mu.Unlock()

	if cancelFn != nil {
		cancelFn()
	}
	return true
}

// ListTasks returns all tracked tasks for (accountID, convID), newest first.
func (tr *TaskRegistry) ListTasks(accountID, convID string) []TaskInfo {
	sk := scopeKey{accountID: NormalizeAccountID(accountID), convID: strings.TrimSpace(convID)}
	tr.mu.Lock()
	defer tr.mu.Unlock()
	bucket, ok := tr.scopes[sk]
	if !ok || len(bucket.tasks) == 0 {
		return []TaskInfo{}
	}
	out := make([]TaskInfo, 0, len(bucket.tasks))
	for _, entry := range bucket.tasks {
		out = append(out, entry.info)
	}
	sort.Slice(out, func(i, j int) bool {
		if out[i].StartedAtUnix != out[j].StartedAtUnix {
			return out[i].StartedAtUnix > out[j].StartedAtUnix
		}
		return out[i].ID > out[j].ID
	})
	return out
}

// GetTaskOutput returns a task's info and its buffered output lines, checking accountID if non-empty.
func (tr *TaskRegistry) GetTaskOutput(accountID, taskID string) (TaskInfo, []string, bool) {
	acct := NormalizeAccountID(accountID)
	tr.mu.Lock()
	defer tr.mu.Unlock()
	entry, ok := tr.byID[taskID]
	if !ok {
		return TaskInfo{}, nil, false
	}
	if strings.TrimSpace(accountID) != "" && entry.info.AccountID != acct {
		return TaskInfo{}, nil, false
	}
	return entry.info, entry.buf.snapshot(), true
}

func (tr *TaskRegistry) pruneCompletedLocked(bucket *scopeBucket) {
	doneCount := 0
	for _, id := range bucket.order {
		if e, ok := bucket.tasks[id]; ok && e.info.Status != "running" {
			doneCount++
		}
	}
	if doneCount <= tr.maxDone {
		return
	}
	drop := doneCount - tr.maxDone
	newOrder := make([]string, 0, len(bucket.order)-drop)
	for _, id := range bucket.order {
		e, ok := bucket.tasks[id]
		if !ok {
			continue
		}
		if drop > 0 && e.info.Status != "running" {
			delete(bucket.tasks, id)
			delete(tr.byID, id)
			drop--
			continue
		}
		newOrder = append(newOrder, id)
	}
	bucket.order = newOrder
}

func (tr *TaskRegistry) evictScopesLocked() {
	if len(tr.scopes) < tr.maxScp {
		return
	}
	var oldestKey scopeKey
	var oldestTime time.Time
	found := false
	for k, b := range tr.scopes {
		hasRunning := false
		for _, e := range b.tasks {
			if e.info.Status == "running" {
				hasRunning = true
				break
			}
		}
		if hasRunning {
			continue
		}
		if !found || b.lastUsed.Before(oldestTime) {
			oldestKey = k
			oldestTime = b.lastUsed
			found = true
		}
	}
	if !found {
		return
	}
	if b, ok := tr.scopes[oldestKey]; ok {
		for id := range b.tasks {
			delete(tr.byID, id)
		}
		delete(tr.scopes, oldestKey)
	}
}

// TaskOutputWriter streams raw bytes line-by-line into TaskRegistry.
type TaskOutputWriter struct {
	mu      sync.Mutex
	reg     *TaskRegistry
	taskID  string
	partial string
}

// NewOutputWriter creates an io.Writer that splits streamed output into lines for taskID.
func (tr *TaskRegistry) NewOutputWriter(taskID string) *TaskOutputWriter {
	return &TaskOutputWriter{reg: tr, taskID: taskID}
}

func (w *TaskOutputWriter) Write(p []byte) (int, error) {
	if len(p) == 0 {
		return 0, nil
	}
	w.mu.Lock()
	defer w.mu.Unlock()
	chunk := w.partial + string(p)
	for {
		idx := strings.IndexByte(chunk, '\n')
		if idx < 0 {
			break
		}
		line := strings.TrimSuffix(chunk[:idx], "\r")
		w.reg.AppendLine(w.taskID, line)
		chunk = chunk[idx+1:]
	}
	// Guard against unbounded single-line binary/minified output.
	for len(chunk) > 16384 {
		w.reg.AppendLine(w.taskID, chunk[:16384])
		chunk = chunk[16384:]
	}
	w.partial = chunk
	return len(p), nil
}

// Flush emits any trailing partial line without a newline.
func (w *TaskOutputWriter) Flush() {
	w.mu.Lock()
	defer w.mu.Unlock()
	if w.partial != "" {
		w.reg.AppendLine(w.taskID, strings.TrimSuffix(w.partial, "\r"))
		w.partial = ""
	}
}

// EnsureWorkspaceDir creates and returns the cache workspace directory for (accountID, convID).
func EnsureWorkspaceDir(baseDir, accountID, convID string) (string, error) {
	if baseDir == "" {
		cacheDir, err := os.UserCacheDir()
		if err != nil || cacheDir == "" {
			cacheDir = "/tmp"
		}
		baseDir = filepath.Join(cacheDir, "gemini-remote", "workspaces")
	}
	dir := filepath.Join(baseDir, scopeHash(accountID, convID))
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return "", err
	}
	return dir, nil
}
