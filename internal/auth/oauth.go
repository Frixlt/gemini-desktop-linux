package auth

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/config"
	"io"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"sync"
	"time"
)

func NewManager() *Manager {
	var rt http.RoundTripper = http.DefaultTransport
	if base, ok := http.DefaultTransport.(*http.Transport); ok {
		tr := base.Clone()
		tr.Proxy = config.ProxyFunc()
		rt = tr
	}
	return &Manager{
		httpClient: &http.Client{
			Timeout:   20 * time.Second,
			Transport: rt,
		},
	}
}

const (
	AuthURL  = "https://accounts.google.com/o/oauth2/auth"
	TokenURL = "https://www.googleapis.com/oauth2/v4/token"
)

func resolveCredentials() (string, string, error) {
	id := strings.TrimSpace(os.Getenv("GEMINI_REMOTE_CLIENT_ID"))
	secret := strings.TrimSpace(os.Getenv("GEMINI_REMOTE_CLIENT_SECRET"))
	if id == "" || secret == "" {
		if cfg, err := config.LoadOrInit(); err == nil {
			if id == "" {
				id = strings.TrimSpace(cfg.OAuthClientID)
			}
			if secret == "" {
				secret = strings.TrimSpace(cfg.OAuthClientSecret)
			}
		}
	}
	// If an additional profile has no dedicated OAuth keys, share those from the default profile (~/.config/gemini-remote/config.json).
	if (id == "" || secret == "") && config.ActiveProfile() != "" {
		if defDir, err := config.DefaultConfigDir(); err == nil {
			if raw, rerr := os.ReadFile(filepath.Join(defDir, "config.json")); rerr == nil {
				var defCfg struct {
					OAuthClientID     string `json:"oauth_client_id"`
					OAuthClientSecret string `json:"oauth_client_secret"`
				}
				if json.Unmarshal(raw, &defCfg) == nil {
					if id == "" {
						id = strings.TrimSpace(defCfg.OAuthClientID)
					}
					if secret == "" {
						secret = strings.TrimSpace(defCfg.OAuthClientSecret)
					}
				}
			}
		}
	}
	if id == "" || secret == "" {
		return "", "", errors.New("OAuth Client ID/Secret is not configured (run 'gemini-remote extract-keys <path-to-Gemini.app>' or set oauth_client_id and oauth_client_secret in ~/.config/gemini-remote/config.json)")
	}
	return id, secret, nil
}

var clientIDRegex = regexp.MustCompile(`[0-9]{10,15}-[a-z0-9]{20,40}\.apps\.googleusercontent\.com`)

// ExtractCredentialsFromApp extracts the OAuth 2.0 Client ID and masked Client Secret
// from a macOS Gemini.app bundle or executable binary.
func ExtractCredentialsFromApp(appOrBinPath string) (string, string, error) {
	target := appOrBinPath
	if st, err := os.Stat(target); err == nil && st.IsDir() {
		cand := filepath.Join(target, "Contents", "MacOS", "Gemini")
		if _, err := os.Stat(cand); err == nil {
			target = cand
		}
	}
	data, err := os.ReadFile(target)
	if err != nil {
		return "", "", fmt.Errorf("failed to read binary (%s): %w", target, err)
	}

	clientID := string(clientIDRegex.Find(data))
	if clientID == "" {
		return "", "", errors.New("Google OAuth Client ID (*.apps.googleusercontent.com) not found in binary")
	}

	// Scan for a 35-byte sequence: "GOCSPX-" (7 bytes) + 28 alphanumeric/special bytes
	prefix := []byte("GOCSPX-")
	const secretLen = 35
	var clientSecret string

	for i := 0; i+secretLen <= len(data); i++ {
		key := data[i] ^ prefix[0]
		match := true
		for j := 1; j < len(prefix); j++ {
			if (data[i+j] ^ key) != prefix[j] {
				match = false
				break
			}
		}
		if !match {
			continue
		}
		buf := make([]byte, secretLen)
		valid := true
		for j := 0; j < secretLen; j++ {
			c := data[i+j] ^ key
			if j >= len(prefix) && !isSecretChar(c) {
				valid = false
				break
			}
			buf[j] = c
		}
		if valid {
			clientSecret = string(buf)
			break
		}
	}

	if clientSecret == "" {
		return "", "", errors.New("Google OAuth Client Secret not found in binary")
	}
	return clientID, clientSecret, nil
}

func isSecretChar(c byte) bool {
	return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '-' || c == '_'
}

// Scopes lists all 18 OAuth scopes requested by macOS Gemini.app.
var Scopes = []string{
	"openid",
	"https://www.googleapis.com/auth/userinfo.email",
	"https://www.googleapis.com/auth/userinfo.profile",
	"https://www.googleapis.com/auth/assistant",
	"https://www.googleapis.com/auth/client_channel",
	"https://www.googleapis.com/auth/gemini",
	"https://www.googleapis.com/auth/calendar",
	"https://www.googleapis.com/auth/drive",
	"https://www.googleapis.com/auth/photos.image.readonly",
	"https://www.googleapis.com/auth/photospicker.mediaitems.readonly",
	"https://www.googleapis.com/auth/oauth_integrations",
	"https://www.googleapis.com/auth/experimentsandconfigs",
	"https://www.googleapis.com/auth/cclog",
	"https://www.googleapis.com/auth/supportcontent",
	"https://www.googleapis.com/auth/mobile_user_preferences",
	"https://www.googleapis.com/auth/notifications",
	"https://www.googleapis.com/auth/cloud-platform",
	"https://www.googleapis.com/auth/aicode",
}

// TokenData represents the OAuth2 token structure stored on disk.
type TokenData struct {
	AccessToken  string    `json:"access_token"`
	RefreshToken string    `json:"refresh_token"`
	TokenType    string    `json:"token_type"`
	Expiry       time.Time `json:"expiry"`
	Scope        string    `json:"scope,omitempty"`
}

type refreshFlight struct {
	done  chan struct{}
	token string
	err   error
}

// Manager handles OAuth token loading, automatic refresh, and interactive login.
type Manager struct {
	mu            sync.Mutex
	token         *TokenData
	loadedMtime   time.Time
	lastStatCheck time.Time
	httpClient    *http.Client

	refreshMu  sync.Mutex
	refreshing *refreshFlight

	credMu       sync.Mutex
	clientID     string
	clientSecret string
}

// CloseIdleConnections flushes pooled OAuth HTTP connections after proxy changes.
func (m *Manager) CloseIdleConnections() {
	if m != nil && m.httpClient != nil {
		m.httpClient.CloseIdleConnections()
	}
}

func (m *Manager) getCredentials() (string, string, error) {
	m.credMu.Lock()
	if m.clientID != "" && m.clientSecret != "" {
		id, sec := m.clientID, m.clientSecret
		m.credMu.Unlock()
		return id, sec, nil
	}
	m.credMu.Unlock()

	id, sec, err := resolveCredentials()
	if err != nil {
		return "", "", err
	}
	m.credMu.Lock()
	m.clientID = id
	m.clientSecret = sec
	m.credMu.Unlock()
	return id, sec, nil
}

// LoadFromDisk reads the saved token from disk.
func (m *Manager) LoadFromDisk() error {
	m.mu.Lock()
	defer m.mu.Unlock()
	return m.loadUnlocked()
}

func (m *Manager) saveLocked() error {
	if m.token == nil {
		return nil
	}
	p, err := config.TokenPath()
	if err != nil {
		return err
	}
	data, err := json.MarshalIndent(m.token, "", "  ")
	if err != nil {
		return err
	}
	f, err := os.CreateTemp(filepath.Dir(p), ".token-*.tmp")
	if err != nil {
		return err
	}
	tmp := f.Name()
	cleanup := func() {
		_ = f.Close()
		_ = os.Remove(tmp)
	}
	if err := f.Chmod(0o600); err != nil {
		cleanup()
		return err
	}
	if _, err := f.Write(data); err != nil {
		cleanup()
		return err
	}
	if err := f.Sync(); err != nil {
		cleanup()
		return err
	}
	if err := f.Close(); err != nil {
		_ = os.Remove(tmp)
		return err
	}
	if err := os.Rename(tmp, p); err != nil {
		_ = os.Remove(tmp)
		return err
	}
	if st, serr := os.Stat(p); serr == nil {
		m.loadedMtime = st.ModTime()
	}
	m.lastStatCheck = time.Now()
	return nil
}

// AccessToken returns a valid access token, automatically refreshing via the refresh token when nearing expiry.
// Refresh network calls run outside the global lock and are coalesced via singleflight.
func (m *Manager) AccessToken(ctx context.Context) (string, error) {
	return m.getAccessToken(ctx, false)
}

// ForceRefresh forces a token refresh via the refresh token when the server returns 401/UNAUTHENTICATED.
func (m *Manager) ForceRefresh(ctx context.Context) (string, error) {
	return m.getAccessToken(ctx, true)
}

func (m *Manager) getAccessToken(ctx context.Context, force bool) (string, error) {
	m.mu.Lock()
	var prevAccess string
	if m.token != nil {
		prevAccess = m.token.AccessToken
	}
	if m.token == nil {
		if err := m.loadUnlocked(); err != nil {
			m.mu.Unlock()
			return "", fmt.Errorf("no saved OAuth token (run 'gemini-remote login'): %w", err)
		}
	} else if force || m.token.RefreshToken == "" || time.Until(m.token.Expiry) <= 2*time.Minute || time.Since(m.lastStatCheck) >= 2*time.Second {
		m.lastStatCheck = time.Now()
		if m.reloadIfDiskNewerLocked() && force && m.token.AccessToken != "" && m.token.AccessToken != prevAccess && time.Until(m.token.Expiry) > 2*time.Minute {
			tok := m.token.AccessToken
			m.mu.Unlock()
			return tok, nil
		}
	}
	if !force && m.token.AccessToken != "" && time.Until(m.token.Expiry) > 2*time.Minute {
		tok := m.token.AccessToken
		m.mu.Unlock()
		return tok, nil
	}
	refreshTok := m.token.RefreshToken
	m.mu.Unlock()

	if refreshTok == "" {
		return "", errors.New("missing refresh_token; run 'gemini-remote login'")
	}
	return m.refreshSingleflight(ctx, refreshTok, force)
}

func (m *Manager) refreshSingleflight(ctx context.Context, refreshTok string, force bool) (string, error) {
	m.refreshMu.Lock()
	if fl := m.refreshing; fl != nil {
		m.refreshMu.Unlock()
		select {
		case <-fl.done:
			return fl.token, fl.err
		case <-ctx.Done():
			return "", ctx.Err()
		}
	}

	// Double-check whether a just-finished singleflight already refreshed the token
	if !force {
		m.mu.Lock()
		if m.token != nil && m.token.AccessToken != "" && time.Until(m.token.Expiry) > 2*time.Minute {
			tok := m.token.AccessToken
			m.mu.Unlock()
			m.refreshMu.Unlock()
			return tok, nil
		}
		if m.token != nil && m.token.RefreshToken != "" {
			refreshTok = m.token.RefreshToken
		}
		m.mu.Unlock()
	}

	fl := &refreshFlight{done: make(chan struct{})}
	m.refreshing = fl
	m.refreshMu.Unlock()

	// Run in a separate goroutine with a detached timeout context so cancellation of the first caller does not fail other waiters.
	go func() {
		defer func() {
			m.refreshMu.Lock()
			if m.refreshing == fl {
				m.refreshing = nil
			}
			m.refreshMu.Unlock()
			close(fl.done)
		}()
		reqCtx, cancel := context.WithTimeout(context.WithoutCancel(ctx), 20*time.Second)
		defer cancel()
		fl.token, fl.err = m.doRefreshHTTP(reqCtx, refreshTok)
	}()

	select {
	case <-fl.done:
		return fl.token, fl.err
	case <-ctx.Done():
		return "", ctx.Err()
	}
}

func (m *Manager) exchangeRefreshToken(ctx context.Context, refreshTok string) (*TokenData, error) {
	clientID, clientSecret, err := m.getCredentials()
	if err != nil {
		return nil, err
	}
	form := url.Values{
		"client_id":     {clientID},
		"client_secret": {clientSecret},
		"refresh_token": {refreshTok},
		"grant_type":    {"refresh_token"},
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, TokenURL, strings.NewReader(form.Encode()))
	if err != nil {
		return nil, err
	}
	req.Header.Set("Content-Type", "application/x-www-form-urlencoded")

	resp, err := m.httpClient.Do(req)
	if err != nil {
		return nil, err
	}
	defer resp.Body.Close()
	body, _ := io.ReadAll(resp.Body)
	if resp.StatusCode != http.StatusOK {
		return nil, fmt.Errorf("OAuth token refresh failed (HTTP %d): %s", resp.StatusCode, string(body))
	}

	var raw struct {
		AccessToken  string `json:"access_token"`
		RefreshToken string `json:"refresh_token"`
		ExpiresIn    int    `json:"expires_in"`
		TokenType    string `json:"token_type"`
		Scope        string `json:"scope"`
	}
	if err := json.Unmarshal(body, &raw); err != nil {
		return nil, err
	}
	if strings.TrimSpace(raw.AccessToken) == "" {
		return nil, errors.New("OAuth token refresh response returned empty access_token")
	}
	if raw.ExpiresIn <= 0 {
		raw.ExpiresIn = 3600
	}

	tok := &TokenData{
		AccessToken:  raw.AccessToken,
		RefreshToken: refreshTok,
		TokenType:    raw.TokenType,
		Expiry:       time.Now().Add(time.Duration(raw.ExpiresIn) * time.Second),
		Scope:        raw.Scope,
	}
	if raw.RefreshToken != "" {
		tok.RefreshToken = raw.RefreshToken
	}
	return tok, nil
}
