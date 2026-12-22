package localapi

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"github.com/sam/gemini-remote-linux/internal/auth"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"github.com/sam/gemini-remote-linux/internal/robin"
	"net"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"reflect"
	"sync/atomic"
	"testing"
	"time"
	"unsafe"
)

func TestLocalAPIServerHealth(t *testing.T) {
	sock := filepath.Join(t.TempDir(), "test.sock")
	cfg := &config.Config{
		DeviceID:   "TEST-DEV-ID",
		DeviceName: "TestLinux",
	}
	srv := NewServer(cfg, nil, sock)

	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	errCh := make(chan error, 1)
	go func() {
		errCh <- srv.Serve(ctx)
	}()

	cli := &http.Client{
		Transport: &http.Transport{
			DialContext: func(ctx context.Context, _, _ string) (net.Conn, error) {
				return net.Dial("unix", sock)
			},
		},
		Timeout: 2 * time.Second,
	}

	var resp *http.Response
	var err error
	for i := 0; i < 20; i++ {
		resp, err = cli.Get("http://unix/health")
		if err == nil {
			break
		}
		time.Sleep(25 * time.Millisecond)
	}
	if err != nil {
		t.Fatalf("/health request failed: %v", err)
	}
	defer resp.Body.Close()

	var body map[string]any
	if err := json.NewDecoder(resp.Body).Decode(&body); err != nil {
		t.Fatalf("JSON decode failed: %v", err)
	}
	if body["ok"] != true || body["device_id"] != "TEST-DEV-ID" {
		t.Fatalf("unexpected response: %+v", body)
	}

	cancel()
	if err := <-errCh; err != nil {
		t.Fatalf("server shutdown error: %v", err)
	}
}

func newTestRobinClient(t *testing.T, h2RT, imgRT http.RoundTripper) *robin.Client {
	t.Helper()
	t.Setenv("XDG_CONFIG_HOME", t.TempDir())
	authMgr := auth.NewManager()
	if err := authMgr.ImportToken(context.Background(), "ya29.test-localapi-token"); err != nil {
		t.Fatalf("failed to initialize test token: %v", err)
	}
	cfg := &config.Config{
		DeviceID:   "TEST-DEV-SSE",
		DeviceName: "TestLinux",
		Locale:     "ko-KR",
		TimeZone:   "Asia/Seoul",
	}
	cli := robin.NewClient(cfg, authMgr, nil, nil)

	setHTTPClientField := func(fieldName string, rt http.RoundTripper) {
		if rt == nil {
			return
		}
		typ := reflect.TypeOf(cli).Elem()
		sf, ok := typ.FieldByName(fieldName)
		if !ok {
			t.Fatalf("robin.Client.%s field not found", fieldName)
		}
		ptr := (**http.Client)(unsafe.Add(unsafe.Pointer(cli), sf.Offset))
		*ptr = &http.Client{Transport: rt}
	}
	setHTTPClientField("h2Client", h2RT)
	setHTTPClientField("imageClient", imgRT)
	return cli
}

func TestSingleflightCancelIsolation(t *testing.T) {
	var sf singleflightGroup[string]
	started := make(chan struct{})
	release := make(chan struct{})
	var calls atomic.Int32

	ctx1, cancel1 := context.WithCancel(context.Background())
	errCh1 := make(chan error, 1)
	go func() {
		_, err := sf.Do(ctx1, "k", func(runCtx context.Context) (string, error) {
			calls.Add(1)
			close(started)
			<-release
			if runCtx.Err() != nil {
				return "", runCtx.Err()
			}
			return "ok-value", nil
		})
		errCh1 <- err
	}()

	<-started

	resCh2 := make(chan string, 1)
	errCh2 := make(chan error, 1)
	go func() {
		v, err := sf.Do(context.Background(), "k", func(runCtx context.Context) (string, error) {
			calls.Add(1)
			return "should-not-run", nil
		})
		resCh2 <- v
		errCh2 <- err
	}()

	// Canceling the first caller must not affect the shared execution or the second waiter.
	time.Sleep(15 * time.Millisecond)
	cancel1()
	if err := <-errCh1; !errors.Is(err, context.Canceled) {
		t.Fatalf("first caller should receive context.Canceled: %v", err)
	}

	close(release)
	if err := <-errCh2; err != nil {
		t.Fatalf("second waiter should complete successfully: %v", err)
	}
	if got := <-resCh2; got != "ok-value" {
		t.Fatalf("unexpected result: %q", got)
	}
	if calls.Load() != 1 {
		t.Fatalf("singleflight should execute only once: %d", calls.Load())
	}
}

func TestWorkspaceStoreNotebookCleanupBatchAndSchedulerDedup(t *testing.T) {
	st := &WorkspaceStore{
		dir:           t.TempDir(),
		runningScheds: make(map[string]bool),
	}
	st.load()

	nb, err := st.UpsertNotebook(Notebook{Title: "Test Notebook"})
	if err != nil {
		t.Fatalf("failed to create notebook: %v", err)
	}
	if err := st.AddConversationToNotebook(nb.ID, "c_1"); err != nil {
		t.Fatalf("failed to link conversation: %v", err)
	}
	if err := st.DeleteNotebook(nb.ID); err != nil {
		t.Fatalf("failed to delete notebook: %v", err)
	}
	prefs := st.GetPreferences()
	if _, exists := prefs.NotebookLinks[nb.ID]; exists {
		t.Fatalf("orphaned link remained for deleted notebook")
	}

	st.AddLibraryEntries([]LibraryEntry{
		{Kind: "image", Title: "a.png"},
		{Kind: "file", Title: "b.txt"},
	})
	if len(st.ListLibrary()) != 2 {
		t.Fatalf("expected 2 batch-saved entries: %d", len(st.ListLibrary()))
	}

	now := time.Date(2026, 11, 21, 9, 0, 10, 0, time.Local)
	task, err := st.CreateSchedule(ScheduledTask{
		Title:        "Morning Briefing",
		Prompt:       "Summarize",
		ScheduleType: "daily",
		TimeOfDay:    "09:00",
	})
	if err != nil {
		t.Fatalf("failed to create scheduled task: %v", err)
	}
	due1 := st.collectDueSchedules(now)
	if len(due1) != 1 || due1[0].ID != task.ID {
		t.Fatalf("expected 1 due task on first collection: %+v", due1)
	}
	// A tick 30s later within the same minute must not duplicate an in-flight task.
	due2 := st.collectDueSchedules(now.Add(30 * time.Second))
	if len(due2) != 0 {
		t.Fatalf("in-flight task collected twice: %+v", due2)
	}
	st.finishScheduleRun(task.ID)
}

func TestEnrichGeneratedImagesRespectsPlaceholderCount(t *testing.T) {
	srv := &Server{
		robinCli:     &robin.Client{},
		mediaCacheAt: time.Now(),
		mediaCache: []proto.AppArtifact{
			{ConversationID: "c_1", URL: "https://example.com/img1.png", Title: "img1", CreatedAtUnix: 1005},
			{ConversationID: "c_1", URL: "https://example.com/img2.png", Title: "img2", CreatedAtUnix: 1020},
		},
	}
	turns := []proto.ConversationTurn{
		{
			TimestampUnix: 1000,
			ModelText:     "First image: http://googleusercontent.com/image_generation_content/0",
		},
		{
			TimestampUnix: 1015,
			ModelText:     "Second image: http://googleusercontent.com/image_generation_content/0",
		},
	}

	srv.enrichGeneratedImages(context.Background(), "c_1", turns)

	if len(turns[0].GeneratedImages) != 1 || turns[0].GeneratedImages[0].URL != "https://example.com/img1.png" {
		t.Fatalf("first turn should match only 1 placeholder: %+v", turns[0].GeneratedImages)
	}
	if len(turns[1].GeneratedImages) != 1 || turns[1].GeneratedImages[0].URL != "https://example.com/img2.png" {
		t.Fatalf("second turn should match the remaining 1 image: %+v", turns[1].GeneratedImages)
	}
}

func TestHandleFeedbackRequiresConversationID(t *testing.T) {
	srv := NewServer(&config.Config{}, nil, filepath.Join(t.TempDir(), "s.sock"))
	req := httptest.NewRequest(http.MethodPost, "/v1/feedback", bytes.NewBufferString(`{"positive":true}`))
	rec := httptest.NewRecorder()
	srv.handleFeedback(rec, req)
	if rec.Code != http.StatusBadRequest {
		t.Fatalf("expected 400 when conversation_id is missing: got %d", rec.Code)
	}
}

func TestHandleFeedbackRequiresTurnIDsWhenRemote(t *testing.T) {
	srv := NewServer(&config.Config{}, &robin.Client{}, filepath.Join(t.TempDir(), "s.sock"))
	req := httptest.NewRequest(http.MethodPost, "/v1/feedback", bytes.NewBufferString(`{"conversation_id":"c_123","positive":true}`))
	rec := httptest.NewRecorder()
	srv.handleFeedback(rec, req)
	if rec.Code != http.StatusBadRequest {
		t.Fatalf("expected 400 when request_id/response_id are missing with remote client: got %d", rec.Code)
	}
}

func TestPreferencesCloseToTrayDefaultAndPatch(t *testing.T) {
	dir := t.TempDir()
	st := &WorkspaceStore{
		dir:           dir,
		runningScheds: make(map[string]bool),
	}
	st.load()

	prefs := st.GetPreferences()
	if prefs.CloseToTray == nil || !*prefs.CloseToTray {
		t.Fatalf("default close_to_tray should be true: %+v", prefs.CloseToTray)
	}

	updated, err := st.PatchPreferences(map[string]any{"close_to_tray": false})
	if err != nil {
		t.Fatalf("PatchPreferences failed: %v", err)
	}
	if updated.CloseToTray == nil || *updated.CloseToTray {
		t.Fatalf("failed to patch close_to_tray=false: %+v", updated.CloseToTray)
	}

	// false should persist after reloading from disk.
	st2 := &WorkspaceStore{
		dir:           dir,
		runningScheds: make(map[string]bool),
	}
	st2.load()
	reloaded := st2.GetPreferences()
	if reloaded.CloseToTray == nil || *reloaded.CloseToTray {
		t.Fatalf("close_to_tray=false should persist after reload: %+v", reloaded.CloseToTray)
	}
}

func TestPreferencesSidebarWidthPatchAndClamp(t *testing.T) {
	dir := t.TempDir()
	st := &WorkspaceStore{
		dir:           dir,
		runningScheds: make(map[string]bool),
	}
	st.load()

	if got := st.GetPreferences().SidebarWidth; got != 0 {
		t.Fatalf("default sidebar_width should be 0 (use UI default): %d", got)
	}

	// Save in-range value
	updated, err := st.PatchPreferences(map[string]any{"sidebar_width": float64(360)})
	if err != nil {
		t.Fatalf("PatchPreferences(360) failed: %v", err)
	}
	if updated.SidebarWidth != 360 {
		t.Fatalf("sidebar_width=360 not applied: %d", updated.SidebarWidth)
	}

	// Verify lower and upper clamp bounds
	low, err := st.PatchPreferences(map[string]any{"sidebar_width": float64(100)})
	if err != nil || low.SidebarWidth != SidebarMinWidth {
		t.Fatalf("lower clamp failed: width=%d, err=%v", low.SidebarWidth, err)
	}
	high, err := st.PatchPreferences(map[string]any{"sidebar_width": float64(900)})
	if err != nil || high.SidebarWidth != SidebarMaxWidth {
		t.Fatalf("upper clamp failed: width=%d, err=%v", high.SidebarWidth, err)
	}

	// Verify persistence across disk reload
	st2 := &WorkspaceStore{
		dir:           dir,
		runningScheds: make(map[string]bool),
	}
	st2.load()
	if got := st2.GetPreferences().SidebarWidth; got != SidebarMaxWidth {
		t.Fatalf("sidebar_width=%d should persist after reload: %d", SidebarMaxWidth, got)
	}
}

func TestPreferencesThinkingLevelZeroPersistence(t *testing.T) {
	dir := t.TempDir()
	st := &WorkspaceStore{
		dir:           dir,
		runningScheds: make(map[string]bool),
	}
	st.load()

	// On initial launch (no ui_prefs.json), default should be ThinkingLevelMedium.
	if got := st.GetPreferences().ThinkingLevel; got != proto.ThinkingLevelMedium {
		t.Fatalf("initial default thinking_level should be %d: got=%d", proto.ThinkingLevelMedium, got)
	}

	// After setting ThinkingLevel=0 (auto), 0 should persist across reload.
	updated, err := st.PatchPreferences(map[string]any{"thinking_level": float64(0)})
	if err != nil {
		t.Fatalf("failed to patch thinking_level=0: %v", err)
	}
	if updated.ThinkingLevel != 0 {
		t.Fatalf("patched thinking_level should be 0: got=%d", updated.ThinkingLevel)
	}

	st2 := &WorkspaceStore{
		dir:           dir,
		runningScheds: make(map[string]bool),
	}
	st2.load()
	if got := st2.GetPreferences().ThinkingLevel; got != 0 {
		t.Fatalf("thinking_level=0 (auto) should persist after reload: got=%d", got)
	}

	// Legacy config files missing the thinking_level key should default to ThinkingLevelMedium.
	legacyDir := t.TempDir()
	if err := os.WriteFile(filepath.Join(legacyDir, "ui_prefs.json"), []byte(`{"theme_mode":"dark"}`), 0o600); err != nil {
		t.Fatalf("failed to write legacy config: %v", err)
	}
	stLegacy := &WorkspaceStore{
		dir:           legacyDir,
		runningScheds: make(map[string]bool),
	}
	stLegacy.load()
	if got := stLegacy.GetPreferences().ThinkingLevel; got != proto.ThinkingLevelMedium {
		t.Fatalf("ui_prefs.json without key should default to %d: got=%d", proto.ThinkingLevelMedium, got)
	}
}

func TestPreferencesAndNotebooksDeepCopy(t *testing.T) {
	st := &WorkspaceStore{
		dir:           t.TempDir(),
		runningScheds: make(map[string]bool),
	}
	st.load()

	if err := st.SetUnreadOverride("c_1", true); err != nil {
		t.Fatalf("SetUnreadOverride failed: %v", err)
	}
	nb, err := st.UpsertNotebook(Notebook{
		Title:           "Notebook",
		Sources:         []string{"src-a"},
		ConversationIDs: []string{"c_1"},
	})
	if err != nil {
		t.Fatalf("UpsertNotebook failed: %v", err)
	}
	if err := st.AddConversationToNotebook(nb.ID, "c_2"); err != nil {
		t.Fatalf("AddConversationToNotebook failed: %v", err)
	}

	// Mutating PatchPreferences return value must not corrupt internal store state.
	patched, err := st.PatchPreferences(map[string]any{"theme_mode": "dark"})
	if err != nil {
		t.Fatalf("PatchPreferences failed: %v", err)
	}
	*patched.CloseToTray = false
	patched.UnreadOverrides["c_1"] = false
	patched.UnreadOverrides["c_mutated"] = true
	patched.NotebookLinks[nb.ID][0] = "mutated_conv"

	gotPrefs := st.GetPreferences()
	if gotPrefs.CloseToTray == nil || !*gotPrefs.CloseToTray {
		t.Fatalf("mutating PatchPreferences returned pointer corrupted internal CloseToTray")
	}
	if !gotPrefs.UnreadOverrides["c_1"] || gotPrefs.UnreadOverrides["c_mutated"] {
		t.Fatalf("mutating PatchPreferences returned map corrupted internal UnreadOverrides: %+v", gotPrefs.UnreadOverrides)
	}
	if gotPrefs.NotebookLinks[nb.ID][0] != "c_2" {
		t.Fatalf("mutating PatchPreferences returned slice corrupted internal NotebookLinks: %+v", gotPrefs.NotebookLinks)
	}

	// Mutating ListNotebooks returned slices must not corrupt internal store state.
	list := st.ListNotebooks()
	if len(list) != 1 {
		t.Fatalf("expected 1 notebook: %d", len(list))
	}
	list[0].Sources[0] = "mutated-src"
	list[0].ConversationIDs[0] = "mutated-conv"

	listAgain := st.ListNotebooks()
	if listAgain[0].Sources[0] != "src-a" {
		t.Fatalf("mutating ListNotebooks Sources corrupted internal state: %+v", listAgain[0].Sources)
	}
	if listAgain[0].ConversationIDs[0] != "c_1" {
		t.Fatalf("mutating ListNotebooks ConversationIDs corrupted internal state: %+v", listAgain[0].ConversationIDs)
	}
}
