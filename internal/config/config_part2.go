package config

import (
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"sync"
)

// LocaleForLanguage maps a UI language preference ("system", "ru", "en", "ko", "ja", "zh")
// to a BCP-47 locale tag sent to the RobinService API.
func LocaleForLanguage(lang string) string {
	switch strings.ToLower(strings.TrimSpace(lang)) {
	case "ru":
		return "ru-RU"
	case "en":
		return "en-US"
	case "ko":
		return "ko-KR"
	case "ja":
		return "ja-JP"
	case "zh":
		return "zh-CN"
	default:
		return DetectSystemLocale()
	}
}

// GetLocale returns the configured locale in a thread-safe manner.
func (c *Config) GetLocale() string {
	if c == nil {
		return DetectSystemLocale()
	}
	c.mu.RLock()
	v := c.Locale
	c.mu.RUnlock()
	if strings.TrimSpace(v) == "" {
		return DetectSystemLocale()
	}
	return v
}

// SetLocale updates the configured locale in a thread-safe manner.
func (c *Config) SetLocale(locale string) {
	if c == nil {
		return
	}
	locale = strings.TrimSpace(locale)
	if locale == "" {
		locale = DetectSystemLocale()
	}
	c.mu.Lock()
	c.Locale = locale
	c.mu.Unlock()
}

// GetTimeZone returns the configured timezone in a thread-safe manner.
func (c *Config) GetTimeZone() string {
	if c == nil {
		return "UTC"
	}
	c.mu.RLock()
	v := c.TimeZone
	c.mu.RUnlock()
	if strings.TrimSpace(v) == "" {
		return "UTC"
	}
	return v
}

// GetAppVersion returns the configured app version in a thread-safe manner.
func (c *Config) GetAppVersion() string {
	if c == nil {
		return DefaultAppVersion
	}
	c.mu.RLock()
	v := c.AppVersion
	c.mu.RUnlock()
	if strings.TrimSpace(v) == "" {
		return DefaultAppVersion
	}
	return v
}

// GetObsidianVaultDir returns the configured Obsidian vault path in a thread-safe manner.
func (c *Config) GetObsidianVaultDir() string {
	if c == nil {
		return ""
	}
	c.mu.RLock()
	defer c.mu.RUnlock()
	return c.ObsidianVaultDir
}

var (
	profileMu     sync.RWMutex
	activeProfile string
)

// NormalizeProfile validates and normalizes a profile name. Empty or "default" refers to the default profile ("").
func NormalizeProfile(raw string) (string, error) {
	p := strings.TrimSpace(raw)
	if p == "" || strings.EqualFold(p, "default") {
		return "", nil
	}
	if len(p) > 32 {
		return "", fmt.Errorf("profile name is too long (max 32 characters): %q", p)
	}
	for _, r := range p {
		if !((r >= 'a' && r <= 'z') || (r >= 'A' && r <= 'Z') || (r >= '0' && r <= '9') || r == '-' || r == '_') {
			return "", fmt.Errorf("profile name may only contain letters, digits, '-', and '_': %q", p)
		}
	}
	return p, nil
}

// SetProfile sets the active profile for the current process.
func SetProfile(raw string) error {
	norm, err := NormalizeProfile(raw)
	if err != nil {
		return err
	}
	profileMu.Lock()
	activeProfile = norm
	profileMu.Unlock()
	return nil
}

// ActiveProfile returns the current active profile name (empty string for the default profile).
func ActiveProfile() string {
	profileMu.RLock()
	p := activeProfile
	profileMu.RUnlock()
	if p != "" {
		return p
	}
	if env := strings.TrimSpace(os.Getenv("GEMINI_REMOTE_PROFILE")); env != "" {
		if norm, err := NormalizeProfile(env); err == nil {
			return norm
		}
	}
	return ""
}

// DefaultConfigDir returns the config directory for the default profile (~/.config/gemini-remote).
func DefaultConfigDir() (string, error) {
	base := os.Getenv("XDG_CONFIG_HOME")
	if base == "" {
		home, err := os.UserHomeDir()
		if err != nil {
			return "", err
		}
		base = filepath.Join(home, ".config")
	}
	dir := filepath.Join(base, "gemini-remote")
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return "", err
	}
	return dir, nil
}

// ConfigDir returns the config directory for the active profile.
// Default profile uses ~/.config/gemini-remote; named profiles use ~/.config/gemini-remote/profiles/<profile>.
func ConfigDir() (string, error) {
	baseDir, err := DefaultConfigDir()
	if err != nil {
		return "", err
	}
	profile := ActiveProfile()
	if profile == "" {
		return baseDir, nil
	}
	dir := filepath.Join(baseDir, "profiles", profile)
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return "", err
	}
	return dir, nil
}

// ListProfiles returns the default profile ("default") and any created additional profiles.
func ListProfiles() ([]string, error) {
	baseDir, err := DefaultConfigDir()
	if err != nil {
		return nil, err
	}
	res := []string{"default"}
	entries, err := os.ReadDir(filepath.Join(baseDir, "profiles"))
	if err != nil {
		if errors.Is(err, os.ErrNotExist) {
			return res, nil
		}
		return nil, err
	}
	for _, e := range entries {
		if e.IsDir() {
			if norm, err := NormalizeProfile(e.Name()); err == nil && norm != "" {
				res = append(res, norm)
			}
		}
	}
	return res, nil
}

// ConfigDirForProfile returns the config directory for an explicit profile name
// without modifying the process-wide ActiveProfile.
func ConfigDirForProfile(rawProfile string, create bool) (string, error) {
	norm, err := NormalizeProfile(rawProfile)
	if err != nil {
		return "", err
	}
	baseDir, err := DefaultConfigDir()
	if err != nil {
		return "", err
	}
	if norm == "" {
		return baseDir, nil
	}
	dir := filepath.Join(baseDir, "profiles", norm)
	if create {
		if err := os.MkdirAll(dir, 0o700); err != nil {
			return "", err
		}
	}
	return dir, nil
}

// ConfigPathForProfile returns config.json path for the given profile.
func ConfigPathForProfile(rawProfile string, create bool) (string, error) {
	dir, err := ConfigDirForProfile(rawProfile, create)
	if err != nil {
		return "", err
	}
	return filepath.Join(dir, "config.json"), nil
}

// TokenPathForProfile returns token.json path for the given profile.
func TokenPathForProfile(rawProfile string, create bool) (string, error) {
	dir, err := ConfigDirForProfile(rawProfile, create)
	if err != nil {
		return "", err
	}
	return filepath.Join(dir, "token.json"), nil
}

// SocketPathForProfile returns the Unix domain socket path for the given profile.
func SocketPathForProfile(rawProfile string) (string, error) {
	norm, err := NormalizeProfile(rawProfile)
	if err != nil {
		return "", err
	}
	sockName := "gemini-remote.sock"
	if norm != "" {
		sockName = fmt.Sprintf("gemini-remote-%s.sock", norm)
	}
	if runtimeDir := os.Getenv("XDG_RUNTIME_DIR"); runtimeDir != "" {
		if st, err := os.Stat(runtimeDir); err == nil && st.IsDir() {
			return filepath.Join(runtimeDir, sockName), nil
		}
	}
	dir, err := ConfigDirForProfile(norm, false)
	if err != nil {
		return "", err
	}
	return filepath.Join(dir, "daemon.sock"), nil
}

// ReadProfileAccountMeta reads cached account name/email from a profile's config.json if present.
func ReadProfileAccountMeta(rawProfile string) (name, email string) {
	p, err := ConfigPathForProfile(rawProfile, false)
	if err != nil {
		return "", ""
	}
	data, err := os.ReadFile(p)
	if err != nil {
		return "", ""
	}
	var meta struct {
		AccountName  string `json:"account_name"`
		AccountEmail string `json:"account_email"`
	}
	if err := json.Unmarshal(data, &meta); err != nil {
		return "", ""
	}
	return strings.TrimSpace(meta.AccountName), strings.TrimSpace(meta.AccountEmail)
}

// SeedProfileProxy copies proxy settings into a newly created profile's config.json
// if that profile does not yet have a config.json, so OAuth login works through the proxy immediately.
func SeedProfileProxy(rawProfile string, proxy ProxyConfig) error {
	p, err := ConfigPathForProfile(rawProfile, true)
	if err != nil {
		return err
	}
	if _, err := os.Stat(p); err == nil {
		return nil // already initialized
	}
	cfg := &Config{Proxy: proxy}
	cfg.applyDefaults()
	data, err := json.MarshalIndent(cfg, "", "  ")
	if err != nil {
		return err
	}
	return writeFileAtomic(p, data, 0o600)
}

// ConfigPath returns the path to the config file.
func ConfigPath() (string, error) {
	dir, err := ConfigDir()
	if err != nil {
		return "", err
	}
	return filepath.Join(dir, "config.json"), nil
}

// TokenPath returns the path where the OAuth token is stored.
func TokenPath() (string, error) {
	dir, err := ConfigDir()
	if err != nil {
		return "", err
	}
	return filepath.Join(dir, "token.json"), nil
}

// SocketPath returns the path to the local IPC Unix domain socket.
func SocketPath() (string, error) {
	return SocketPathForProfile(ActiveProfile())
}

// LoadOrInit loads the config file, or initializes and saves defaults only when it does not exist.
// On permission/I/O errors or JSON parse errors, it returns an error without overwriting config.json.
func LoadOrInit() (*Config, error) {
	p, err := ConfigPath()
	if err != nil {
		return nil, err
	}
	data, err := os.ReadFile(p)
	if err != nil {
		if !errors.Is(err, os.ErrNotExist) {
			return nil, fmt.Errorf("failed to read config file (%s): %w", p, err)
		}
		cfg := &Config{}
		cfg.applyDefaults()
		if err := cfg.Save(); err != nil {
			return nil, err
		}
		_ = SetActiveProxy(cfg.GetProxy())
		return cfg, nil
	}
	var cfg Config
	if err := json.Unmarshal(data, &cfg); err != nil {
		return nil, fmt.Errorf("failed to parse config file (%s) JSON: %w", p, err)
	}
	cfg.applyDefaults()
	_ = SetActiveProxy(cfg.GetProxy())
	return &cfg, nil
}

func (c *Config) applyDefaults() {
	if strings.TrimSpace(c.DeviceID) == "" {
		c.DeviceID = newUUIDv4()
	}
	c.DeviceID = strings.ToUpper(strings.TrimSpace(c.DeviceID))
	if strings.TrimSpace(c.DeviceName) == "" {
		host, err := os.Hostname()
		if err != nil || host == "" {
			host = "Linux-Mac-Bridge"
		}
		c.DeviceName = host
	}
	// Default to "macOS" for macOS Gemini.app protocol compatibility.
	if strings.TrimSpace(c.OSType) == "" {
		c.OSType = "macOS"
	}
	if strings.TrimSpace(c.OSVersion) == "" {
		c.OSVersion = DefaultOSVersion
	}
	if strings.TrimSpace(c.OSBuild) == "" {
		c.OSBuild = DefaultOSBuild
	}
	if strings.TrimSpace(c.AppVersion) == "" {
		c.AppVersion = DefaultAppVersion
	}
	if strings.TrimSpace(c.Locale) == "" {
		c.Locale = DetectSystemLocale()
	}
	if strings.TrimSpace(c.TimeZone) == "" {
		c.TimeZone = detectTimeZone()
	}
	if len(c.ConnectedFolders) == 0 {
		home, _ := os.UserHomeDir()
		if home != "" {
			gitRepo := filepath.Join(home, "dev", "git-repo")
			if st, err := os.Stat(gitRepo); err == nil && st.IsDir() {
				c.ConnectedFolders = []string{gitRepo}
			} else {
				c.ConnectedFolders = []string{home}
			}
		}
	}
	if len(c.MCPServers) == 0 {
		c.MCPServers = []MCPServerConfig{
			{
				ServerID:    "git",
				DisplayName: "Git",
				Instruction: "Local Git repository inspection and management tools",
				Enabled:     true,
			},
			{
				ServerID:    "obsidian",
				DisplayName: "Obsidian",
				Instruction: "Local Markdown and Obsidian note search and editing tools",
				Enabled:     true,
			},
		}
	}
}

// Save writes the configuration to disk atomically.
func (c *Config) Save() error {
	c.saveMu.Lock()
	defer c.saveMu.Unlock()
	p, err := ConfigPath()
	if err != nil {
		return err
	}
	c.mu.RLock()
	data, err := json.MarshalIndent(c, "", "  ")
	c.mu.RUnlock()
	if err != nil {
		return err
	}
	return writeFileAtomic(p, data, 0o600)
}
