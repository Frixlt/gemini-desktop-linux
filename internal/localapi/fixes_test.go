package localapi

import (
	"bytes"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
)

func TestValidateAllowedLocalFileFailClosed(t *testing.T) {
	fakeHome := t.TempDir()
	t.Setenv("HOME", fakeHome)
	t.Setenv("XDG_CONFIG_HOME", filepath.Join(fakeHome, ".config"))
	t.Setenv("XDG_DATA_HOME", filepath.Join(fakeHome, ".local", "share"))

	outsideDir := t.TempDir()
	outsideFile := filepath.Join(outsideDir, "secret.txt")
	if err := os.WriteFile(outsideFile, []byte("nope"), 0o600); err != nil {
		t.Fatalf("write outside file: %v", err)
	}

	s := &Server{cfg: nil}
	if _, err := s.validateAllowedLocalFile(outsideFile); err == nil {
		t.Fatalf("expected validateAllowedLocalFile to fail closed when s.cfg == nil")
	}

	// File inside defaultAttachmentPreviewRoots() (HOME/Downloads) should be allowed.
	dlDir := filepath.Join(fakeHome, "Downloads")
	if err := os.MkdirAll(dlDir, 0o700); err != nil {
		t.Fatalf("mkdir Downloads: %v", err)
	}
	allowedFile := filepath.Join(dlDir, "ok.png")
	if err := os.WriteFile(allowedFile, []byte("ok"), 0o600); err != nil {
		t.Fatalf("write allowed file: %v", err)
	}
	if _, err := s.validateAllowedLocalFile(allowedFile); err != nil {
		t.Fatalf("expected file in Downloads to be allowed, got error: %v", err)
	}

	// Expanded sensitive paths must be blocked.
	sensitivePaths := []string{
		filepath.Join(fakeHome, ".config", "gcloud", "credentials.db"),
		filepath.Join(fakeHome, ".kube", "config"),
		filepath.Join(fakeHome, ".docker", "config.json"),
		filepath.Join(fakeHome, ".netrc"),
		filepath.Join(fakeHome, ".git-credentials"),
		filepath.Join(fakeHome, ".local", "share", "keyrings", "login.keyring"),
	}
	for _, p := range sensitivePaths {
		if !isSensitiveLocalPath(p) {
			t.Errorf("expected %q to be treated as sensitive", p)
		}
	}

	// Non-ErrNotExist EvalSymlinks error (symlink loop) must fail closed.
	loopA := filepath.Join(dlDir, "loopA")
	loopB := filepath.Join(dlDir, "loopB")
	_ = os.Symlink(loopB, loopA)
	_ = os.Symlink(loopA, loopB)
	if _, err := s.validateAllowedLocalFile(filepath.Join(loopA, "file.txt")); err == nil {
		t.Fatalf("expected symlink loop parent to fail closed")
	}
}

func TestProxyHandlersRedactCredentials(t *testing.T) {
	t.Cleanup(func() {
		_ = config.SetActiveProxy(config.ProxyConfig{})
	})
	secret := "proxy-pass-redact-test"
	rawURL := "http://user:" + secret + "@127.0.0.1:8080"
	if err := config.SetActiveProxy(config.ProxyConfig{Enabled: true, URL: rawURL}); err != nil {
		t.Fatalf("SetActiveProxy: %v", err)
	}

	s := NewServer(nil, nil, filepath.Join(t.TempDir(), "test.sock"))

	// GET /v1/proxy
	rec := httptest.NewRecorder()
	s.handleGetProxy(rec, httptest.NewRequest(http.MethodGet, "/v1/proxy", nil))
	if rec.Code != http.StatusOK {
		t.Fatalf("GET /v1/proxy status = %d", rec.Code)
	}
	if strings.Contains(rec.Body.String(), secret) {
		t.Fatalf("GET /v1/proxy leaked proxy secret: %s", rec.Body.String())
	}

	// PATCH /v1/proxy
	body, _ := json.Marshal(map[string]any{"enabled": true, "url": rawURL})
	rec2 := httptest.NewRecorder()
	s.handlePatchProxy(rec2, httptest.NewRequest(http.MethodPatch, "/v1/proxy", bytes.NewReader(body)))
	if rec2.Code != http.StatusOK {
		t.Fatalf("PATCH /v1/proxy status = %d body=%s", rec2.Code, rec2.Body.String())
	}
	if strings.Contains(rec2.Body.String(), secret) {
		t.Fatalf("PATCH /v1/proxy leaked proxy secret: %s", rec2.Body.String())
	}
}

func TestEOFTurnRecoveryAndMerge(t *testing.T) {
	// mergeRecoveredTurn preserves ConfirmationRequest and does not truncate longer base text.
	base := &proto.ChatStreamChunk{
		ConversationID: "c1",
		Text:           "This is a much longer already-streamed response text.",
	}
	turn := proto.ConversationTurn{
		ConversationID:      "c1",
		RequestID:           "r2",
		ModelText:           "Short.",
		ConfirmationRequest: &proto.ToolConfirmation{DenyText: "Cancel"},
	}
	merged := mergeRecoveredTurn(base, "c1", turn)
	if merged.Text != base.Text {
		t.Fatalf("mergeRecoveredTurn truncated longer text: got=%q want=%q", merged.Text, base.Text)
	}
	if merged.ConfirmationRequest == nil || merged.ConfirmationRequest.DenyText != "Cancel" {
		t.Fatalf("mergeRecoveredTurn dropped ConfirmationRequest: %+v", merged.ConfirmationRequest)
	}

	// findRecoveredTurn breaks timestamp ties by ResponseID/RequestID and keeps first on full ties.
	turns := []proto.ConversationTurn{
		{RequestID: "req-same", ResponseID: "resp-1", ModelText: "newest", TimestampUnix: 1000},
		{RequestID: "req-same", ResponseID: "resp-1", ModelText: "stale-tie", TimestampUnix: 1000},
	}
	got, ok := findRecoveredTurn(turns, "", "")
	if !ok || got.ModelText != "newest" {
		t.Fatalf("findRecoveredTurn picked %q on full timestamp+ID tie, want newest", got.ModelText)
	}
}

func TestWorkspaceStoreSaveFailureDoesNotCommit(t *testing.T) {
	// Point st.dir to a regular file so CreateTemp fails cleanly without depending on root permissions.
	blocker := filepath.Join(t.TempDir(), "not-a-dir")
	if err := os.WriteFile(blocker, []byte("x"), 0o600); err != nil {
		t.Fatalf("write blocker file: %v", err)
	}
	st := &WorkspaceStore{
		dir: blocker,
		prefs: UIPreferences{
			SelectedModelID: "initial-model",
		},
	}

	got, err := st.PatchPreferences(map[string]any{"selected_model_id": "new-model"})
	if err == nil {
		t.Fatalf("expected PatchPreferences error when store dir is invalid")
	}
	if got.SelectedModelID != "initial-model" || st.GetPreferences().SelectedModelID != "initial-model" {
		t.Fatalf("in-memory prefs mutated on save failure: got=%q cur=%q", got.SelectedModelID, st.GetPreferences().SelectedModelID)
	}

	if _, err := st.UpsertNotebook(Notebook{Title: "Should Fail"}); err == nil {
		t.Fatalf("expected UpsertNotebook error when store dir is invalid")
	}
	if len(st.ListNotebooks()) != 0 {
		t.Fatalf("in-memory notebooks mutated on save failure: %+v", st.ListNotebooks())
	}

	if _, err := st.CreateSchedule(ScheduledTask{Title: "Should Fail"}); err == nil {
		t.Fatalf("expected CreateSchedule error when store dir is invalid")
	}
	if len(st.ListSchedules()) != 0 {
		t.Fatalf("in-memory schedules mutated on save failure: %+v", st.ListSchedules())
	}
}
