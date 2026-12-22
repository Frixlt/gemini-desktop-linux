package localapi

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"net/http"
	"os/exec"
	"strconv"
	"strings"
	"time"
)

// handleListSkills lists server skills (default list uses a 20s TTL cache with singleflight).
func (s *Server) handleListSkills(w http.ResponseWriter, r *http.Request) {
	if !s.requireRobinClient(w) {
		return
	}
	q := r.URL.Query()
	includeContent := q.Get("include_content") == "1" || strings.EqualFold(q.Get("include_content"), "true")
	pageToken := strings.TrimSpace(q.Get("page_token"))
	pageSize := int32(50)
	if ps := strings.TrimSpace(q.Get("page_size")); ps != "" {
		if n, err := strconv.Atoi(ps); err == nil && n > 0 && n <= 100 {
			pageSize = int32(n)
		}
	}
	forceRefresh := q.Get("refresh") == "1" || strings.EqualFold(q.Get("refresh"), "true")
	if !includeContent && pageToken == "" && pageSize == 50 && !forceRefresh {
		res, err := s.skillsCache.GetOrDo(r.Context(), 20*time.Second, func(ctx context.Context) (*proto.ListSkillsResult, error) {
			return s.robinCli.ListSkills(ctx, false, 50, "")
		})
		if err != nil {
			writeError(w, http.StatusBadGateway, err)
			return
		}
		writeJSON(w, http.StatusOK, res)
		return
	}
	res, err := s.robinCli.ListSkills(r.Context(), includeContent, pageSize, pageToken)
	if err != nil {
		writeError(w, http.StatusBadGateway, err)
		return
	}
	writeJSON(w, http.StatusOK, res)
}

// handleSetSkillEnabled toggles the enabled state of a server skill.
func (s *Server) handleSetSkillEnabled(w http.ResponseWriter, r *http.Request) {
	if !s.requireRobinClient(w) {
		return
	}
	skillID := strings.TrimSpace(r.PathValue("id"))
	if skillID == "" {
		writeError(w, http.StatusBadRequest, errors.New("skill id is required"))
		return
	}
	var body struct {
		Enabled bool `json:"enabled"`
	}
	dec := json.NewDecoder(http.MaxBytesReader(w, r.Body, 2<<20))
	if err := dec.Decode(&body); err != nil {
		writeError(w, http.StatusBadRequest, fmt.Errorf("invalid JSON body: %w", err))
		return
	}
	updated, err := s.robinCli.SetSkillEnabled(r.Context(), skillID, body.Enabled)
	if err != nil {
		writeError(w, http.StatusBadGateway, err)
		return
	}
	s.skillsCache.Invalidate()
	writeJSON(w, http.StatusOK, map[string]any{"skill": updated})
}

// handleCheckGeminiQuota queries live quota info via the CheckGeminiQuota RPC.
func (s *Server) handleCheckGeminiQuota(w http.ResponseWriter, r *http.Request) {
	if !s.requireRobinClient(w) {
		return
	}
	var contexts []proto.QuotaContext
	q := r.URL.Query()
	var qc proto.QuotaContext
	hasCtx := false
	if v, err := strconv.Atoi(strings.TrimSpace(q.Get("mode"))); err == nil && v != 0 {
		qc.Mode = int32(v)
		hasCtx = true
	}
	if v, err := strconv.Atoi(strings.TrimSpace(q.Get("action"))); err == nil && v != 0 {
		qc.Action = int32(v)
		hasCtx = true
	}
	if v, err := strconv.Atoi(strings.TrimSpace(q.Get("user_tier"))); err == nil && v != 0 {
		qc.UserTier = int32(v)
		hasCtx = true
	}
	if hasCtx {
		contexts = append(contexts, qc)
	}
	res, err := s.robinCli.CheckGeminiQuota(r.Context(), contexts)
	if err != nil {
		writeError(w, http.StatusBadGateway, err)
		return
	}
	writeJSON(w, http.StatusOK, res)
}

// handleBatchPinConversations pins or unpins multiple conversations in a single request (1.153).
func (s *Server) handleBatchPinConversations(w http.ResponseWriter, r *http.Request) {
	if !s.requireRobinClient(w) {
		return
	}
	var body struct {
		ConversationIDs []string `json:"conversation_ids"`
		Pinned          bool     `json:"pinned"`
	}
	if err := decodeJSONBody(w, r, &body); err != nil {
		writeDecodeError(w, err)
		return
	}
	if len(body.ConversationIDs) == 0 {
		writeError(w, http.StatusBadRequest, errors.New("conversation_ids is required"))
		return
	}
	if err := s.robinCli.BatchPinConversations(r.Context(), body.ConversationIDs, body.Pinned); err != nil {
		writeError(w, http.StatusBadGateway, err)
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{
		"ok":     true,
		"count":  len(body.ConversationIDs),
		"pinned": body.Pinned,
	})
}

// handleListImports lists external AI conversation import history (20s TTL cache with singleflight).
func (s *Server) handleListImports(w http.ResponseWriter, r *http.Request) {
	if !s.requireRobinClient(w) {
		return
	}
	forceRefresh := r.URL.Query().Get("refresh") == "1" || strings.EqualFold(r.URL.Query().Get("refresh"), "true")
	var (
		entries []proto.ImportEntry
		err     error
	)
	if forceRefresh {
		entries, err = s.robinCli.ListImports(r.Context())
	} else {
		entries, err = s.importsCache.GetOrDo(r.Context(), 20*time.Second, s.robinCli.ListImports)
	}
	if err != nil {
		writeError(w, http.StatusBadGateway, err)
		return
	}
	if entries == nil {
		entries = []proto.ImportEntry{}
	}
	writeJSON(w, http.StatusOK, map[string]any{"entries": entries})
}

// handleDeleteImport deletes an external AI import record and invalidates the cache.
func (s *Server) handleDeleteImport(w http.ResponseWriter, r *http.Request) {
	if !s.requireRobinClient(w) {
		return
	}
	importID := strings.TrimSpace(r.PathValue("id"))
	if importID == "" {
		writeError(w, http.StatusBadRequest, errors.New("import id is required"))
		return
	}
	if err := s.robinCli.DeleteImport(r.Context(), importID); err != nil {
		writeError(w, http.StatusBadGateway, err)
		return
	}
	s.importsCache.Invalidate()
	writeJSON(w, http.StatusOK, map[string]bool{"ok": true})
}

// DetectedBrowser describes a known desktop web browser and whether it is installed locally.
type DetectedBrowser struct {
	ID        string `json:"id"`
	Name      string `json:"name"`
	Binary    string `json:"binary"`
	Installed bool   `json:"installed"`
}

// BrowserSettingsResponse is returned by GET /v1/browser and PATCH /v1/browser.
type BrowserSettingsResponse struct {
	PreferredBrowser string            `json:"preferred_browser"`
	Permission       string            `json:"permission"`
	DetectedBrowsers []DetectedBrowser `json:"detected_browsers"`
}

type browserCandidateSpec struct {
	id         string
	name       string
	binaries   []string
	flatpakIDs []string
}

var knownBrowsers = []browserCandidateSpec{
	{
		id:         "zen",
		name:       "Zen Browser",
		binaries:   []string{"zen-browser", "zen"},
		flatpakIDs: []string{"app.zen_browser.zen"},
	},
	{
		id:         "firefox",
		name:       "Firefox",
		binaries:   []string{"firefox"},
		flatpakIDs: []string{"org.mozilla.firefox"},
	},
	{
		id:         "chrome",
		name:       "Google Chrome",
		binaries:   []string{"google-chrome-stable", "google-chrome"},
		flatpakIDs: []string{"com.google.Chrome"},
	},
	{
		id:         "chromium",
		name:       "Chromium",
		binaries:   []string{"chromium", "chromium-browser"},
		flatpakIDs: []string{"org.chromium.Chromium"},
	},
	{
		id:         "brave",
		name:       "Brave",
		binaries:   []string{"brave", "brave-browser"},
		flatpakIDs: []string{"com.brave.Browser"},
	},
}

func installedFlatpakApps(ctx context.Context) map[string]bool {
	apps := make(map[string]bool)
	if _, err := exec.LookPath("flatpak"); err != nil {
		return apps
	}
	fctx, cancel := context.WithTimeout(ctx, 2*time.Second)
	defer cancel()
	out, err := exec.CommandContext(fctx, "flatpak", "list", "--app", "--columns=application").Output()
	if err != nil {
		return apps
	}
	for _, line := range strings.Split(string(out), "\n") {
		id := strings.TrimSpace(line)
		if id != "" {
			apps[id] = true
		}
	}
	return apps
}

func detectBrowsers(ctx context.Context) []DetectedBrowser {
	flatpaks := installedFlatpakApps(ctx)
	res := make([]DetectedBrowser, 0, len(knownBrowsers))
	for _, spec := range knownBrowsers {
		entry := DetectedBrowser{
			ID:        spec.id,
			Name:      spec.name,
			Binary:    spec.binaries[0],
			Installed: false,
		}
		for _, bin := range spec.binaries {
			if _, err := exec.LookPath(bin); err == nil {
				entry.Binary = bin
				entry.Installed = true
				break
			}
		}
		if !entry.Installed {
			for _, appID := range spec.flatpakIDs {
				if flatpaks[appID] {
					entry.Binary = appID
					entry.Installed = true
					break
				}
			}
		}
		res = append(res, entry)
	}
	return res
}

func validatePreferredBrowser(raw string) (string, error) {
	v := strings.TrimSpace(raw)
	if v == "" {
		return "", nil
	}
	if strings.HasPrefix(v, "-") {
		return "", fmt.Errorf("invalid preferred_browser %q: must not start with '-'", v)
	}
	if strings.ContainsAny(v, " \t\r\n") {
		return "", fmt.Errorf("invalid preferred_browser %q: must not contain whitespace", v)
	}
	return v, nil
}

func (s *Server) browserSettingsResponse(ctx context.Context) BrowserSettingsResponse {
	return BrowserSettingsResponse{
		PreferredBrowser: s.cfg.GetPreferredBrowser(),
		Permission:       s.cfg.GetBrowserPermission(),
		DetectedBrowsers: detectBrowsers(ctx),
	}
}

func (s *Server) handleGetBrowser(w http.ResponseWriter, r *http.Request) {
	writeJSON(w, http.StatusOK, s.browserSettingsResponse(r.Context()))
}

func (s *Server) handlePatchBrowser(w http.ResponseWriter, r *http.Request) {
	var body struct {
		PreferredBrowser *string `json:"preferred_browser"`
		Permission       *string `json:"permission"`
	}
	if err := decodeJSONBody(w, r, &body); err != nil {
		writeDecodeError(w, err)
		return
	}
	var (
		nextBrowser string
		hasBrowser  bool
		nextPerm    string
		hasPerm     bool
		err         error
	)
	if body.PreferredBrowser != nil {
		nextBrowser, err = validatePreferredBrowser(*body.PreferredBrowser)
		if err != nil {
			writeError(w, http.StatusBadRequest, err)
			return
		}
		hasBrowser = true
	}
	if body.Permission != nil {
		nextPerm, err = config.NormalizeBrowserPermission(*body.Permission)
		if err != nil {
			writeError(w, http.StatusBadRequest, err)
			return
		}
		hasPerm = true
	}
	if s.cfg != nil {
		if hasBrowser {
			s.cfg.SetPreferredBrowser(nextBrowser)
		}
		if hasPerm {
			s.cfg.SetBrowserPermission(nextPerm)
		}
		if hasBrowser || hasPerm {
			if err := s.cfg.Save(); err != nil {
				writeError(w, http.StatusInternalServerError, fmt.Errorf("failed to save browser settings: %w", err))
				return
			}
		}
	}
	writeJSON(w, http.StatusOK, s.browserSettingsResponse(r.Context()))
}
