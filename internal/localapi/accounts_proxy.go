package localapi

import (
	"context"
	"errors"
	"fmt"
	"net"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"syscall"
	"time"

	"github.com/sam/gemini-remote-linux/internal/config"
)

type proxyResponse struct {
	Enabled  bool   `json:"enabled"`
	URL      string `json:"url"`
	NoProxy  string `json:"no_proxy"`
	EnvProxy string `json:"env_proxy,omitempty"`
}

type proxyPatchRequest struct {
	Enabled *bool   `json:"enabled"`
	URL     *string `json:"url"`
	NoProxy *string `json:"no_proxy"`
}

type proxyTestRequest struct {
	Enabled *bool   `json:"enabled"`
	URL     *string `json:"url"`
	NoProxy *string `json:"no_proxy"`
}

type proxyTestResponse struct {
	OK         bool   `json:"ok"`
	StatusCode int    `json:"status_code,omitempty"`
	LatencyMs  int64  `json:"latency_ms"`
	Error      string `json:"error,omitempty"`
}

// AccountProfileInfo describes a configured Gemini account profile.
type AccountProfileInfo struct {
	Profile       string `json:"profile"`
	Active        bool   `json:"active"`
	LoggedIn      bool   `json:"logged_in"`
	DaemonRunning bool   `json:"daemon_running"`
	Name          string `json:"name,omitempty"`
	Email         string `json:"email,omitempty"`
	SocketPath    string `json:"socket_path,omitempty"`
}

type accountsListResponse struct {
	ActiveProfile string               `json:"active_profile"`
	Accounts      []AccountProfileInfo `json:"accounts"`
}

type accountProfileRequest struct {
	Profile string `json:"profile"`
}

func (s *Server) handleGetProxy(w http.ResponseWriter, r *http.Request) {
	p := config.ActiveProxy()
	if s.cfg != nil {
		p = s.cfg.GetProxy()
	}
	writeJSON(w, http.StatusOK, proxyResponse{
		Enabled:  p.Enabled,
		URL:      config.RedactProxyURL(p.URL),
		NoProxy:  p.NoProxy,
		EnvProxy: config.EnvProxySummary(),
	})
}

func (s *Server) handlePatchProxy(w http.ResponseWriter, r *http.Request) {
	var req proxyPatchRequest
	if err := decodeJSONBody(w, r, &req); err != nil {
		writeDecodeError(w, err)
		return
	}
	cur := config.ActiveProxy()
	if s.cfg != nil {
		cur = s.cfg.GetProxy()
	}
	next := cur
	if req.Enabled != nil {
		next.Enabled = *req.Enabled
	}
	if req.URL != nil {
		next.URL = strings.TrimSpace(*req.URL)
	}
	if req.NoProxy != nil {
		next.NoProxy = strings.TrimSpace(*req.NoProxy)
	}

	if next.URL != "" {
		norm, err := config.NormalizeProxyURL(next.URL)
		if err != nil {
			writeError(w, http.StatusBadRequest, err)
			return
		}
		next.URL = norm
	} else if next.Enabled {
		writeError(w, http.StatusBadRequest, fmt.Errorf("proxy URL cannot be empty when proxy is enabled"))
		return
	}

	if err := config.SetActiveProxy(next); err != nil {
		writeError(w, http.StatusBadRequest, err)
		return
	}
	if s.cfg != nil {
		s.cfg.SetProxy(next)
		if err := s.cfg.Save(); err != nil {
			writeError(w, http.StatusInternalServerError, fmt.Errorf("failed to save proxy config: %w", err))
			return
		}
	}
	if s.robinCli != nil {
		s.robinCli.CloseIdleConnections()
	}

	writeJSON(w, http.StatusOK, proxyResponse{
		Enabled:  next.Enabled,
		URL:      config.RedactProxyURL(next.URL),
		NoProxy:  next.NoProxy,
		EnvProxy: config.EnvProxySummary(),
	})
}

func (s *Server) handleTestProxy(w http.ResponseWriter, r *http.Request) {
	var req proxyTestRequest
	if r.Body != nil && r.ContentLength != 0 {
		if err := decodeJSONBody(w, r, &req); err != nil {
			writeDecodeError(w, err)
			return
		}
	}
	cfg := config.ActiveProxy()
	if s.cfg != nil {
		cfg = s.cfg.GetProxy()
	}
	if req.Enabled != nil {
		cfg.Enabled = *req.Enabled
	}
	if req.URL != nil {
		cfg.URL = strings.TrimSpace(*req.URL)
	}
	if req.NoProxy != nil {
		cfg.NoProxy = strings.TrimSpace(*req.NoProxy)
	}

	proxyFn, err := config.ProxyFuncFor(cfg)
	if err != nil {
		writeJSON(w, http.StatusOK, proxyTestResponse{
			OK:    false,
			Error: err.Error(),
		})
		return
	}

	tr := http.DefaultTransport.(*http.Transport).Clone()
	tr.Proxy = proxyFn
	defer tr.CloseIdleConnections()

	testCtx, cancel := context.WithTimeout(r.Context(), 8*time.Second)
	defer cancel()

	httpReq, err := http.NewRequestWithContext(testCtx, http.MethodGet, "https://www.google.com/generate_204", nil)
	if err != nil {
		writeJSON(w, http.StatusOK, proxyTestResponse{OK: false, Error: err.Error()})
		return
	}
	start := time.Now()
	resp, err := tr.RoundTrip(httpReq)
	elapsed := time.Since(start).Milliseconds()
	if err != nil {
		writeJSON(w, http.StatusOK, proxyTestResponse{
			OK:        false,
			LatencyMs: elapsed,
			Error:     err.Error(),
		})
		return
	}
	defer resp.Body.Close()

	ok := resp.StatusCode >= 200 && resp.StatusCode < 400
	res := proxyTestResponse{
		OK:         ok,
		StatusCode: resp.StatusCode,
		LatencyMs:  elapsed,
	}
	if !ok {
		res.Error = fmt.Sprintf("HTTP %d", resp.StatusCode)
	}
	writeJSON(w, http.StatusOK, res)
}

func isUnixSocketAlive(sockPath string) bool {
	if sockPath == "" {
		return false
	}
	conn, err := net.DialTimeout("unix", sockPath, 150*time.Millisecond)
	if err != nil {
		return false
	}
	_ = conn.Close()
	return true
}

func (s *Server) inspectProfile(profile string, activeNorm string) AccountProfileInfo {
	norm, _ := config.NormalizeProfile(profile)
	displayProf := norm
	if displayProf == "" {
		displayProf = "default"
	}
	tokPath, _ := config.TokenPathForProfile(norm, false)
	sockPath, _ := config.SocketPathForProfile(norm)
	_, tokErr := os.Stat(tokPath)
	isActive := norm == activeNorm

	var name, email string
	if isActive && s.cfg != nil {
		name, email = s.cfg.GetAccountInfo()
	} else {
		name, email = config.ReadProfileAccountMeta(norm)
	}

	return AccountProfileInfo{
		Profile:       displayProf,
		Active:        isActive,
		LoggedIn:      tokErr == nil,
		DaemonRunning: isActive || isUnixSocketAlive(sockPath),
		Name:          name,
		Email:         email,
		SocketPath:    sockPath,
	}
}

func (s *Server) handleListAccounts(w http.ResponseWriter, r *http.Request) {
	profs, err := config.ListProfiles()
	if err != nil {
		writeError(w, http.StatusInternalServerError, err)
		return
	}
	activeNorm := config.ActiveProfile()
	activeDisplay := activeNorm
	if activeDisplay == "" {
		activeDisplay = "default"
	}
	accounts := make([]AccountProfileInfo, 0, len(profs))
	for _, p := range profs {
		accounts = append(accounts, s.inspectProfile(p, activeNorm))
	}
	writeJSON(w, http.StatusOK, accountsListResponse{
		ActiveProfile: activeDisplay,
		Accounts:      accounts,
	})
}

func spawnDaemonForProfile(normProfile string) error {
	exe, err := os.Executable()
	if err != nil {
		return fmt.Errorf("cannot locate gemini-remote binary: %w", err)
	}
	args := []string{}
	logName := "daemon-default.log"
	if normProfile != "" {
		args = append(args, "--profile", normProfile)
		logName = fmt.Sprintf("daemon-%s.log", normProfile)
	}
	args = append(args, "serve")

	stateDir := os.Getenv("XDG_STATE_HOME")
	if stateDir == "" {
		if home, herr := os.UserHomeDir(); herr == nil {
			stateDir = filepath.Join(home, ".local", "state")
		}
	}
	logDir := filepath.Join(stateDir, "gemini-remote")
	_ = os.MkdirAll(logDir, 0o700)
	logFile, _ := os.OpenFile(filepath.Join(logDir, logName), os.O_CREATE|os.O_WRONLY|os.O_APPEND, 0o600)

	cmd := exec.Command(exe, args...)
	cmd.Stdin = nil
	if logFile != nil {
		cmd.Stdout = logFile
		cmd.Stderr = logFile
	}
	cmd.SysProcAttr = &syscall.SysProcAttr{Setsid: true}
	if err := cmd.Start(); err != nil {
		if logFile != nil {
			_ = logFile.Close()
		}
		return fmt.Errorf("failed to start daemon for profile %q: %w", normProfile, err)
	}
	if logFile != nil {
		_ = logFile.Close()
	}
	_ = cmd.Process.Release()
	return nil
}

func ensureProfileDaemonRunning(normProfile string) error {
	sockPath, err := config.SocketPathForProfile(normProfile)
	if err != nil {
		return err
	}
	if isUnixSocketAlive(sockPath) {
		return nil
	}
	if err := spawnDaemonForProfile(normProfile); err != nil {
		return err
	}
	deadline := time.Now().Add(3500 * time.Millisecond)
	for time.Now().Before(deadline) {
		if isUnixSocketAlive(sockPath) {
			return nil
		}
		time.Sleep(100 * time.Millisecond)
	}
	return nil
}

func (s *Server) handleEnsureAccountDaemon(w http.ResponseWriter, r *http.Request) {
	var req accountProfileRequest
	if err := decodeJSONBody(w, r, &req); err != nil {
		writeDecodeError(w, err)
		return
	}
	norm, err := config.NormalizeProfile(req.Profile)
	if err != nil {
		writeError(w, http.StatusBadRequest, err)
		return
	}
	if s.cfg != nil {
		_ = config.SeedProfileProxy(norm, s.cfg.GetProxy())
	} else {
		_, _ = config.ConfigDirForProfile(norm, true)
	}
	if norm != config.ActiveProfile() {
		if err := ensureProfileDaemonRunning(norm); err != nil {
			writeError(w, http.StatusInternalServerError, err)
			return
		}
	}
	info := s.inspectProfile(norm, config.ActiveProfile())
	writeJSON(w, http.StatusOK, info)
}

func (s *Server) handleAccountLogin(w http.ResponseWriter, r *http.Request) {
	var req accountProfileRequest
	if err := decodeJSONBody(w, r, &req); err != nil {
		writeDecodeError(w, err)
		return
	}
	norm, err := config.NormalizeProfile(req.Profile)
	if err != nil {
		writeError(w, http.StatusBadRequest, err)
		return
	}
	if s.cfg != nil {
		if err := config.SeedProfileProxy(norm, s.cfg.GetProxy()); err != nil {
			writeError(w, http.StatusInternalServerError, err)
			return
		}
	} else {
		if _, err := config.ConfigDirForProfile(norm, true); err != nil {
			writeError(w, http.StatusInternalServerError, err)
			return
		}
	}

	exe, err := os.Executable()
	if err != nil {
		writeError(w, http.StatusInternalServerError, fmt.Errorf("cannot locate gemini-remote binary: %w", err))
		return
	}
	args := []string{}
	if norm != "" {
		args = append(args, "--profile", norm)
	}
	args = append(args, "login")

	loginCtx, cancel := context.WithTimeout(r.Context(), 3*time.Minute)
	defer cancel()

	cmd := exec.CommandContext(loginCtx, exe, args...)
	if _, err := cmd.CombinedOutput(); err != nil {
		if errors.Is(loginCtx.Err(), context.DeadlineExceeded) {
			writeError(w, http.StatusBadGateway, fmt.Errorf("OAuth login timed out"))
			return
		}
		writeError(w, http.StatusBadGateway, fmt.Errorf("OAuth login failed (%v); check daemon logs for details", err))
		return
	}

	if norm != config.ActiveProfile() {
		_ = ensureProfileDaemonRunning(norm)
	}
	info := s.inspectProfile(norm, config.ActiveProfile())
	writeJSON(w, http.StatusOK, info)
}
