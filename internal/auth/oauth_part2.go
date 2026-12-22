package auth

import (
	"context"
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/config"
	"io"
	"net"
	"net/http"
	"net/url"
	"os"
	"os/exec"
	"strings"
	"time"
)

func (m *Manager) doRefreshHTTP(ctx context.Context, refreshTok string) (string, error) {
	newTok, err := m.exchangeRefreshToken(ctx, refreshTok)
	if err != nil {
		return "", err
	}

	m.mu.Lock()
	if m.token == nil {
		m.token = &TokenData{RefreshToken: refreshTok}
	}
	m.token.AccessToken = newTok.AccessToken
	if newTok.RefreshToken != "" {
		m.token.RefreshToken = newTok.RefreshToken
	}
	if newTok.TokenType != "" {
		m.token.TokenType = newTok.TokenType
	}
	if newTok.Scope != "" {
		m.token.Scope = newTok.Scope
	}
	m.token.Expiry = newTok.Expiry
	saveErr := m.saveLocked()
	tok := m.token.AccessToken
	m.mu.Unlock()
	if saveErr != nil {
		return "", saveErr
	}
	return tok, nil
}

func (m *Manager) loadUnlocked() error {
	p, err := config.TokenPath()
	if err != nil {
		return err
	}
	st, statErr := os.Stat(p)
	data, err := os.ReadFile(p)
	if err != nil {
		return err
	}
	var td TokenData
	if err := json.Unmarshal(data, &td); err != nil {
		return err
	}
	if td.RefreshToken == "" && td.AccessToken == "" {
		return errors.New("empty token file")
	}
	m.token = &td
	if statErr == nil {
		m.loadedMtime = st.ModTime()
	}
	m.lastStatCheck = time.Now()
	return nil
}

func (m *Manager) reloadIfDiskNewerLocked() bool {
	p, err := config.TokenPath()
	if err != nil {
		return false
	}
	st, err := os.Stat(p)
	if err != nil {
		return false
	}
	if !m.loadedMtime.IsZero() && !st.ModTime().After(m.loadedMtime) {
		return false
	}
	data, err := os.ReadFile(p)
	if err != nil {
		return false
	}
	var td TokenData
	if err := json.Unmarshal(data, &td); err != nil {
		return false
	}
	if td.RefreshToken == "" && td.AccessToken == "" {
		return false
	}
	m.token = &td
	m.loadedMtime = st.ModTime()
	return true
}

// LoginInteractive performs browser-based OAuth login using a local loopback server (127.0.0.1:<port>) and PKCE.
func (m *Manager) LoginInteractive(ctx context.Context, openBrowser bool) error {
	clientID, _, err := resolveCredentials()
	if err != nil {
		return err
	}
	verifier, challenge, err := generatePKCE()
	if err != nil {
		return err
	}
	state, err := randomURLSafe(24)
	if err != nil {
		return err
	}

	ln, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		return fmt.Errorf("failed to create local loopback listener: %w", err)
	}
	defer ln.Close()

	port := ln.Addr().(*net.TCPAddr).Port
	redirectURI := fmt.Sprintf("http://127.0.0.1:%d", port)

	params := url.Values{
		"client_id":             {clientID},
		"redirect_uri":          {redirectURI},
		"response_type":         {"code"},
		"scope":                 {strings.Join(Scopes, " ")},
		"access_type":           {"offline"},
		"prompt":                {"consent"},
		"code_challenge":        {challenge},
		"code_challenge_method": {"S256"},
		"state":                 {state},
	}
	authURL := AuthURL + "?" + params.Encode()

	fmt.Printf("Open the URL below in your browser to sign in with your Google account:\n\n%s\n\n", authURL)
	if openBrowser {
		_ = exec.Command("xdg-open", authURL).Start()
	}

	codeCh := make(chan string, 1)
	errCh := make(chan error, 1)

	mux := http.NewServeMux()
	mux.HandleFunc("/", func(w http.ResponseWriter, r *http.Request) {
		q := r.URL.Query()
		if errStr := q.Get("error"); errStr != "" {
			http.Error(w, "OAuth authentication failed: "+errStr, http.StatusBadRequest)
			select {
			case errCh <- fmt.Errorf("OAuth error: %s", errStr):
			default:
			}
			return
		}
		if q.Get("state") != state {
			http.Error(w, "state mismatch", http.StatusBadRequest)
			return
		}
		code := q.Get("code")
		if code == "" {
			http.Error(w, "missing code parameter", http.StatusBadRequest)
			return
		}
		w.Header().Set("Content-Type", "text/html; charset=utf-8")
		_, _ = io.WriteString(w, "<html><body><h2>Gemini Remote Linux authentication complete. You may close this window.</h2></body></html>")
		select {
		case codeCh <- code:
		default:
		}
	})

	srv := &http.Server{Handler: mux}
	go func() {
		_ = srv.Serve(ln)
	}()
	defer func() {
		shutCtx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
		defer cancel()
		_ = srv.Shutdown(shutCtx)
	}()

	var code string
	select {
	case <-ctx.Done():
		return ctx.Err()
	case err := <-errCh:
		return err
	case code = <-codeCh:
	}

	return m.exchangeCode(ctx, code, verifier, redirectURI)
}

func (m *Manager) exchangeCode(ctx context.Context, code, verifier, redirectURI string) error {
	clientID, clientSecret, err := resolveCredentials()
	if err != nil {
		return err
	}
	form := url.Values{
		"client_id":     {clientID},
		"client_secret": {clientSecret},
		"code":          {code},
		"code_verifier": {verifier},
		"redirect_uri":  {redirectURI},
		"grant_type":    {"authorization_code"},
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, TokenURL, strings.NewReader(form.Encode()))
	if err != nil {
		return err
	}
	req.Header.Set("Content-Type", "application/x-www-form-urlencoded")

	resp, err := m.httpClient.Do(req)
	if err != nil {
		return err
	}
	defer resp.Body.Close()
	body, _ := io.ReadAll(resp.Body)
	if resp.StatusCode != http.StatusOK {
		return fmt.Errorf("authorization code exchange failed (HTTP %d): %s", resp.StatusCode, string(body))
	}

	var raw struct {
		AccessToken  string `json:"access_token"`
		RefreshToken string `json:"refresh_token"`
		ExpiresIn    int    `json:"expires_in"`
		TokenType    string `json:"token_type"`
		Scope        string `json:"scope"`
	}
	if err := json.Unmarshal(body, &raw); err != nil {
		return err
	}
	if strings.TrimSpace(raw.AccessToken) == "" {
		return errors.New("OAuth code exchange response returned empty access_token")
	}
	if raw.ExpiresIn <= 0 {
		raw.ExpiresIn = 3600
	}

	m.mu.Lock()
	defer m.mu.Unlock()
	m.token = &TokenData{
		AccessToken:  raw.AccessToken,
		RefreshToken: raw.RefreshToken,
		TokenType:    raw.TokenType,
		Expiry:       time.Now().Add(time.Duration(raw.ExpiresIn) * time.Second),
		Scope:        raw.Scope,
	}
	return m.saveLocked()
}

// ImportToken registers an externally obtained refresh token (1//...) or access token (ya29...).
func (m *Manager) ImportToken(ctx context.Context, rawToken string) error {
	if strings.HasPrefix(rawToken, "1//") {
		reqCtx, cancel := context.WithTimeout(ctx, 20*time.Second)
		defer cancel()
		newTok, err := m.exchangeRefreshToken(reqCtx, rawToken)
		if err != nil {
			return err
		}
		m.mu.Lock()
		prev := m.token
		m.token = newTok
		if err := m.saveLocked(); err != nil {
			m.token = prev
			m.mu.Unlock()
			return err
		}
		m.mu.Unlock()
		return nil
	}
	m.mu.Lock()
	defer m.mu.Unlock()
	m.token = &TokenData{
		AccessToken: rawToken,
		TokenType:   "Bearer",
		Expiry:      time.Now().Add(55 * time.Minute),
	}
	return m.saveLocked()
}

func generatePKCE() (verifier, challenge string, err error) {
	verifier, err = randomURLSafe(48)
	if err != nil {
		return "", "", err
	}
	sum := sha256.Sum256([]byte(verifier))
	challenge = base64.RawURLEncoding.EncodeToString(sum[:])
	return verifier, challenge, nil
}

func randomURLSafe(n int) (string, error) {
	b := make([]byte, n)
	if _, err := rand.Read(b); err != nil {
		return "", err
	}
	return base64.RawURLEncoding.EncodeToString(b), nil
}
