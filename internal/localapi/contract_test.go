package localapi

import (
	"bytes"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/sam/gemini-remote-linux/internal/config"
)

// TestLocalAPIContractForRustIPC locks down the JSON key names and value type contracts
// for core endpoints deserialized by Rust gemini-ui (ui/src/ipc.rs).
// Any renamed or missing field fails immediately to catch regressions.
func TestLocalAPIContractForRustIPC(t *testing.T) {
	dir := t.TempDir()
	t.Setenv("XDG_CONFIG_HOME", dir)
	st := &WorkspaceStore{
		dir:           dir,
		runningScheds: make(map[string]bool),
	}
	st.load()

	srv := &Server{
		cfg: &config.Config{
			DeviceID:   "TEST-DEVICE-0001",
			DeviceName: "test-workstation",
		},
		sockPath: "/tmp/test-gemini-remote.sock",
		store:    st,
	}

	t.Run("GET /health contract", func(t *testing.T) {
		req := httptest.NewRequest(http.MethodGet, "/health", nil)
		rec := httptest.NewRecorder()
		srv.handleHealth(rec, req)
		if rec.Code != http.StatusOK {
			t.Fatalf("HTTP %d", rec.Code)
		}
		var m map[string]any
		if err := json.Unmarshal(rec.Body.Bytes(), &m); err != nil {
			t.Fatalf("JSON parse failed: %v", err)
		}
		for _, k := range []string{"ok", "device_id", "device_name", "socket"} {
			if _, exists := m[k]; !exists {
				t.Fatalf("missing required /health contract key: %s (body=%s)", k, rec.Body.String())
			}
		}
		if okVal, _ := m["ok"].(bool); !okVal {
			t.Fatalf("ok must be true: %+v", m["ok"])
		}
	})

	t.Run("GET/PATCH /v1/preferences contract", func(t *testing.T) {
		patchBody := []byte(`{
			"selected_model_id": "gemini-3-pro",
			"thinking_level": 4,
			"theme_mode": "dark",
			"language": "ko",
			"personal_intelligence": true,
			"custom_instructions": "Answer concisely",
			"close_to_tray": false,
			"sidebar_width": 320
		}`)
		patchReq := httptest.NewRequest(http.MethodPatch, "/v1/preferences", bytes.NewReader(patchBody))
		patchRec := httptest.NewRecorder()
		srv.handlePatchPreferences(patchRec, patchReq)
		if patchRec.Code != http.StatusOK {
			t.Fatalf("PATCH HTTP %d: %s", patchRec.Code, patchRec.Body.String())
		}

		getReq := httptest.NewRequest(http.MethodGet, "/v1/preferences", nil)
		getRec := httptest.NewRecorder()
		srv.handleGetPreferences(getRec, getReq)
		if getRec.Code != http.StatusOK {
			t.Fatalf("GET HTTP %d", getRec.Code)
		}
		var m map[string]any
		if err := json.Unmarshal(getRec.Body.Bytes(), &m); err != nil {
			t.Fatalf("JSON parse failed: %v", err)
		}
		required := []string{
			"selected_model_id",
			"thinking_level",
			"theme_mode",
			"language",
			"personal_intelligence",
			"custom_instructions",
			"close_to_tray",
			"sidebar_width",
		}
		for _, k := range required {
			if _, exists := m[k]; !exists {
				t.Fatalf("missing required /v1/preferences contract key: %s (body=%s)", k, getRec.Body.String())
			}
		}
		if int(m["sidebar_width"].(float64)) != 320 {
			t.Fatalf("sidebar_width mismatch: %+v", m["sidebar_width"])
		}

		// Verify language preference persistence contract for ja and zh.
		for _, lang := range []string{"ja", "zh", "system"} {
			body := []byte(`{"language":"` + lang + `"}`)
			req := httptest.NewRequest(http.MethodPatch, "/v1/preferences", bytes.NewReader(body))
			rec := httptest.NewRecorder()
			srv.handlePatchPreferences(rec, req)
			if rec.Code != http.StatusOK {
				t.Fatalf("PATCH language=%s HTTP %d: %s", lang, rec.Code, rec.Body.String())
			}
			var got map[string]any
			if err := json.Unmarshal(rec.Body.Bytes(), &got); err != nil {
				t.Fatalf("JSON parse failed: %v", err)
			}
			if got["language"] != lang {
				t.Fatalf("language=%s not persisted: got=%v", lang, got["language"])
			}
		}
	})

	t.Run("Notebook emoji persistence contract", func(t *testing.T) {
		body := []byte(`{"title":"Test Notebook","emoji":"📚","sources":["https://example.com"]}`)
		req := httptest.NewRequest(http.MethodPost, "/v1/notebooks", bytes.NewReader(body))
		rec := httptest.NewRecorder()
		srv.handleUpsertNotebook(rec, req)
		if rec.Code != http.StatusOK {
			t.Fatalf("POST /v1/notebooks HTTP %d: %s", rec.Code, rec.Body.String())
		}
		var saved map[string]any
		if err := json.Unmarshal(rec.Body.Bytes(), &saved); err != nil {
			t.Fatalf("JSON parse failed: %v", err)
		}
		if saved["emoji"] != "📚" {
			t.Fatalf("notebook emoji mismatch: %+v", saved)
		}
	})
}
