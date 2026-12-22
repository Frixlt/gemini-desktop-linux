package localapi

import (
	"bytes"
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
)

func TestValidateAllowedLocalFileFailClosedAndSensitivePaths(t *testing.T) {
	home := t.TempDir()
	t.Setenv("HOME", home)
	t.Setenv("XDG_CONFIG_HOME", filepath.Join(home, ".config"))
	t.Setenv("XDG_DATA_HOME", filepath.Join(home, ".local", "share"))

	outsideDir := t.TempDir()
	outsideFile := filepath.Join(outsideDir, "secret.txt")
	if err := os.WriteFile(outsideFile, []byte("nope"), 0o600); err != nil {
		t.Fatal(err)
	}

	// Nil config must NOT fail open.
	sNil := &Server{}
	if _, err := sNil.validateAllowedLocalFile(outsideFile); err == nil {
		t.Fatalf("expected validateAllowedLocalFile with nil cfg to reject outside path")
	}

	// Empty connected folders must NOT fail open.
	sEmpty := &Server{cfg: &config.Config{}}
	if _, err := sEmpty.validateAllowedLocalFile(outsideFile); err == nil {
		t.Fatalf("expected validateAllowedLocalFile with empty folders to reject outside path")
	}

	// Default attachment preview root (~/Downloads) must still be allowed.
	dlDir := filepath.Join(home, "Downloads")
	if err := os.MkdirAll(dlDir, 0o700); err != nil {
		t.Fatal(err)
	}
	dlFile := filepath.Join(dlDir, "photo.png")
	if err := os.WriteFile(dlFile, []byte("png"), 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := sNil.validateAllowedLocalFile(dlFile); err != nil {
		t.Fatalf("expected default preview root file to be allowed, got: %v", err)
	}

	// Newly blocked sensitive paths must always be rejected even if home is connected.
	sHome := &Server{cfg: &config.Config{ConnectedFolders: []string{home}}}
	sensitive := []string{
		filepath.Join(home, ".config", "gcloud", "credentials.db"),
		filepath.Join(home, ".kube", "config"),
		filepath.Join(home, ".docker", "config.json"),
		filepath.Join(home, ".netrc"),
		filepath.Join(home, ".git-credentials"),
		filepath.Join(home, ".local", "share", "keyrings", "login.keyring"),
	}
	for _, p := range sensitive {
		if err := os.MkdirAll(filepath.Dir(p), 0o700); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte("secret"), 0o600); err != nil {
			t.Fatal(err)
		}
		if !isSensitiveLocalPath(p) {
			t.Errorf("isSensitiveLocalPath(%q) = false, want true", p)
		}
		if _, err := sHome.validateAllowedLocalFile(p); err == nil {
			t.Errorf("expected sensitive path %q to be denied", p)
		}
	}
}

func TestHandleGetAndPatchProxyRedactCredentials(t *testing.T) {
	t.Cleanup(func() {
		_ = config.SetActiveProxy(config.ProxyConfig{})
	})
	t.Setenv("HTTPS_PROXY", "http"+"://envuser:envpass"+"@127.0.0.1:9090")
	t.Setenv("https_proxy", "")
	t.Setenv("ALL_PROXY", "")
	t.Setenv("all_proxy", "")
	t.Setenv("HTTP_PROXY", "")
	t.Setenv("http_proxy", "")

	cfg := &config.Config{}
	cfg.SetProxy(config.ProxyConfig{
		Enabled: true,
		URL:     "http" + "://alice:mysecret" + "@127.0.0.1:8080",
	})
	s := &Server{cfg: cfg}

	req := httptest.NewRequest(http.MethodGet, "/v1/proxy", nil)
	rr := httptest.NewRecorder()
	s.handleGetProxy(rr, req)
	if rr.Code != http.StatusOK {
		t.Fatalf("GET /v1/proxy status=%d body=%s", rr.Code, rr.Body.String())
	}
	body := rr.Body.String()
	for _, secret := range []string{"mysecret", "envpass"} {
		if strings.Contains(body, secret) {
			t.Fatalf("GET /v1/proxy leaked secret %q: %s", secret, body)
		}
	}

	// PATCH with credentials (omit cfg.Save by passing nil cfg so we don't touch real config dir).
	sNoFile := &Server{}
	patchBody, _ := json.Marshal(map[string]any{
		"enabled": true,
		"url":     "socks5h" + "://bob:patchsecret" + "@127.0.0.1:1080",
	})
	preq := httptest.NewRequest(http.MethodPatch, "/v1/proxy", bytes.NewReader(patchBody))
	prr := httptest.NewRecorder()
	sNoFile.handlePatchProxy(prr, preq)
	if prr.Code != http.StatusOK {
		t.Fatalf("PATCH /v1/proxy status=%d body=%s", prr.Code, prr.Body.String())
	}
	pbody := prr.Body.String()
	for _, secret := range []string{"patchsecret", "envpass"} {
		if strings.Contains(pbody, secret) {
			t.Fatalf("PATCH /v1/proxy leaked secret %q: %s", secret, pbody)
		}
	}
}

func TestMergeRecoveredTurnPreservesFieldsAndDoesNotTruncate(t *testing.T) {
	base := &proto.ChatStreamChunk{
		ConversationID: "conv-1",
		Text:           "This is a much longer already streamed response text",
	}
	conf := &proto.ToolConfirmation{Title: "Confirm action"}
	turn := proto.ConversationTurn{
		ConversationID:      "conv-1",
		RequestID:           "req-1",
		ResponseID:          "resp-1",
		ModelText:           "short",
		ConfirmationRequest: conf,
		Aborted:             true,
	}
	got := mergeRecoveredTurn(base, "conv-1", turn)
	if got.Text != base.Text {
		t.Fatalf("mergeRecoveredTurn truncated text: got %q, want %q", got.Text, base.Text)
	}
	if got.ConfirmationRequest == nil || got.ConfirmationRequest.Title != "Confirm action" {
		t.Fatalf("mergeRecoveredTurn dropped ConfirmationRequest: %+v", got.ConfirmationRequest)
	}
	if !got.TreeCompleted {
		t.Fatalf("expected TreeCompleted=true on merged turn")
	}
}

func TestFindRecoveredTurnTieBreaking(t *testing.T) {
	turns := []proto.ConversationTurn{
		{RequestID: "req-a", ResponseID: "resp-1", TimestampUnix: 100},
		{RequestID: "req-b", ResponseID: "resp-2", TimestampUnix: 100},
	}
	got, ok := findRecoveredTurn(turns, "", "")
	if !ok {
		t.Fatal("expected turn to be found")
	}
	if got.ResponseID != "resp-2" {
		t.Fatalf("expected newer ResponseID resp-2 on timestamp tie, got %s", got.ResponseID)
	}

	// Same timestamp and same/empty IDs: must keep first rather than overwriting with stale later entry.
	sameTurns := []proto.ConversationTurn{
		{RequestID: "req-first", TimestampUnix: 200, ModelText: "newest"},
		{RequestID: "req-first", TimestampUnix: 200, ModelText: "stale"},
	}
	got2, ok := findRecoveredTurn(sameTurns, "", "")
	if !ok || got2.ModelText != "newest" {
		t.Fatalf("expected strict tie preservation (newest), got ok=%v text=%q", ok, got2.ModelText)
	}
}

func TestSingleflightGroupRecoversPanic(t *testing.T) {
	var sf singleflightGroup[string]
	done := make(chan error, 2)
	for i := 0; i < 2; i++ {
		go func() {
			_, err := sf.Do(context.Background(), "panic-key", func(context.Context) (string, error) {
				time.Sleep(15 * time.Millisecond)
				panic("boom")
			})
			done <- err
		}()
	}
	for i := 0; i < 2; i++ {
		select {
		case err := <-done:
			if err == nil || !strings.Contains(err.Error(), "panic") {
				t.Fatalf("expected panic error, got %v", err)
			}
		case <-time.After(2 * time.Second):
			t.Fatal("singleflightGroup deadlocked after panic")
		}
	}
}

func TestWorkspaceStoreRollbackOnSaveError(t *testing.T) {
	dir := t.TempDir()
	st := &WorkspaceStore{
		dir: dir,
		prefs: UIPreferences{
			SelectedModelID: "model-initial",
			Language:        "en",
		},
	}
	// Create a directory where ui_prefs.json would be renamed to force os.Rename failure.
	if err := os.Mkdir(filepath.Join(dir, "ui_prefs.json"), 0o700); err != nil {
		t.Fatal(err)
	}

	got, err := st.PatchPreferences(map[string]any{
		"selected_model_id": "model-should-rollback",
		"language":          "ru",
	})
	if err == nil {
		t.Fatal("expected PatchPreferences save error")
	}
	if got.SelectedModelID != "model-initial" || got.Language != "en" {
		t.Fatalf("expected rollback on PatchPreferences error, got %+v", got)
	}
	cur := st.GetPreferences()
	if cur.SelectedModelID != "model-initial" || cur.Language != "en" {
		t.Fatalf("in-memory prefs were not rolled back: %+v", cur)
	}

	if err := st.SetUnreadOverride("conv-1", true); err == nil {
		t.Fatal("expected SetUnreadOverride save error")
	}
	if _, ok := st.GetPreferences().UnreadOverrides["conv-1"]; ok {
		t.Fatal("UnreadOverrides was not rolled back on save error")
	}
}

func TestMediaCacheGenerationPreventsStaleWrite(t *testing.T) {
	s := &Server{}
	s.mediaMu.Lock()
	startGen := s.mediaGen
	s.mediaMu.Unlock()

	s.invalidateMediaCache()

	s.mediaMu.Lock()
	if s.mediaGen != startGen+1 {
		t.Fatalf("expected mediaGen to increment from %d to %d, got %d", startGen, startGen+1, s.mediaGen)
	}
	if !s.mediaCacheAt.IsZero() {
		t.Fatalf("expected mediaCacheAt to be zero after invalidateMediaCache")
	}
	s.mediaMu.Unlock()
}
