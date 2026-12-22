package config

import (
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"sync"
)

const (
	MaxBootstrapFileSize = 32768 // 0x8000 bytes (matches macOS Gemini.app limit)
	DefaultOSVersion     = "15.4.0"
	DefaultOSBuild       = "24E248"
	DefaultAppVersion    = "1.2026.0820001"
)

// MCPServerConfig holds connection settings for an external or built-in MCP server.
type MCPServerConfig struct {
	ServerID    string            `json:"server_id"`
	DisplayName string            `json:"display_name"`
	Instruction string            `json:"instruction,omitempty"`
	Command     string            `json:"command,omitempty"`
	Args        []string          `json:"args,omitempty"`
	Env         map[string]string `json:"env,omitempty"`
	Enabled     bool              `json:"enabled"`
}

// MCPBridgeConfig holds default runtime settings for the `gemini-remote mcp-serve` MCP bridge server.
type MCPBridgeConfig struct {
	DefaultModel         string `json:"default_model,omitempty"`
	DefaultThinkingLevel string `json:"default_thinking_level,omitempty"` // "", "auto", "low", "medium", "high"
	DefaultDeviceID      string `json:"default_device_id,omitempty"`      // Empty defaults to local PC (DeviceID)
	DefaultAgentTask     *bool  `json:"default_agent_task,omitempty"`     // Defaults to true when unset
	DefaultTemporary     bool   `json:"default_temporary,omitempty"`
}

// EffectiveAgentTask returns whether agent_task is enabled by default (true when unset).
func (b MCPBridgeConfig) EffectiveAgentTask() bool {
	if b.DefaultAgentTask == nil {
		return true
	}
	return *b.DefaultAgentTask
}

// NormalizeThinkingLevel normalizes a thinking level string and converts it to the protocol enum value.
func NormalizeThinkingLevel(raw string) (string, int32, error) {
	switch strings.ToLower(strings.TrimSpace(raw)) {
	case "", "auto", "0":
		return "auto", 0, nil
	case "low", "1":
		return "low", 1, nil
	case "medium", "med", "4":
		return "medium", 4, nil
	case "high", "2":
		return "high", 2, nil
	default:
		return "", 0, fmt.Errorf("unsupported thinking level: %q (choose auto, low, medium, or high)", raw)
	}
}

// Config holds persistent configuration for the gemini-remote-linux daemon.
type Config struct {
	mu     sync.RWMutex `json:"-"`
	saveMu sync.Mutex   `json:"-"`

	DeviceID          string            `json:"device_id"`
	DeviceName        string            `json:"device_name"`
	OSType            string            `json:"os_type"`
	OSVersion         string            `json:"os_version"`
	OSBuild           string            `json:"os_build"`
	AppVersion        string            `json:"app_version"`
	Locale            string            `json:"locale"`
	TimeZone          string            `json:"time_zone"`
	ConnectedFolders  []string          `json:"connected_folders"`
	MCPServers        []MCPServerConfig `json:"mcp_servers"`
	MCPBridge         MCPBridgeConfig   `json:"mcp_bridge,omitempty"`
	RemoteEnabled     *bool             `json:"remote_enabled,omitempty"`
	ComputerUse       ComputerUseConfig `json:"computer_use,omitzero"`
	ObsidianVaultDir  string            `json:"obsidian_vault_dir,omitempty"`
	OAuthClientID     string            `json:"oauth_client_id,omitempty"`
	OAuthClientSecret string            `json:"oauth_client_secret,omitempty"`
	Proxy             ProxyConfig       `json:"proxy,omitempty"`
	AccountEmail      string            `json:"account_email,omitempty"`
	AccountName       string            `json:"account_name,omitempty"`
	PreferredBrowser  string            `json:"preferred_browser,omitempty"`
	BrowserPermission string            `json:"browser_permission,omitempty"`
}

// ComputerUseApp represents an app allowed or blocked for Computer Use.
type ComputerUseApp struct {
	ID   string `json:"id"`
	Name string `json:"name"`
}

// ComputerUseConfig holds settings for Computer Use. Disabled until enabled by the user.
type ComputerUseConfig struct {
	Enabled      bool             `json:"enabled,omitempty"`
	AllowAllApps bool             `json:"allow_all_apps,omitempty"`
	AllowedApps  []ComputerUseApp `json:"allowed_apps,omitempty"`
	BlockedApps  []ComputerUseApp `json:"blocked_apps,omitempty"`
	FastMode     bool             `json:"fast_mode,omitempty"`
	FastPlan     bool             `json:"fast_plan,omitempty"`
	Chrome       bool             `json:"chrome,omitempty"`
	A11yByUs     bool             `json:"a11y_by_us,omitempty"`
}

func (c ComputerUseConfig) clone() ComputerUseConfig {
	c.AllowedApps = append([]ComputerUseApp(nil), c.AllowedApps...)
	c.BlockedApps = append([]ComputerUseApp(nil), c.BlockedApps...)
	return c
}

// GetComputerUse returns a thread-safe copy of the Computer Use settings.
func (c *Config) GetComputerUse() ComputerUseConfig {
	if c == nil {
		return ComputerUseConfig{}
	}
	c.mu.RLock()
	defer c.mu.RUnlock()
	return c.ComputerUse.clone()
}

// SetComputerUse updates the Computer Use settings in a thread-safe manner.
func (c *Config) SetComputerUse(v ComputerUseConfig) {
	if c == nil {
		return
	}
	c.mu.Lock()
	c.ComputerUse = v.clone()
	c.mu.Unlock()
}

// NormalizeBrowserPermission validates and normalizes a browser automation permission string.
// Valid values are "", "always", "ask", and "disabled". Empty defaults to "always".
func NormalizeBrowserPermission(raw string) (string, error) {
	switch strings.ToLower(strings.TrimSpace(raw)) {
	case "", "always":
		return "always", nil
	case "ask":
		return "ask", nil
	case "disabled":
		return "disabled", nil
	default:
		return "", fmt.Errorf("unsupported browser permission: %q (choose always, ask, or disabled)", raw)
	}
}

// GetPreferredBrowser returns the configured preferred browser in a thread-safe manner.
func (c *Config) GetPreferredBrowser() string {
	if c == nil {
		return ""
	}
	c.mu.RLock()
	defer c.mu.RUnlock()
	return strings.TrimSpace(c.PreferredBrowser)
}

// SetPreferredBrowser updates the configured preferred browser in a thread-safe manner.
func (c *Config) SetPreferredBrowser(browser string) {
	if c == nil {
		return
	}
	c.mu.Lock()
	c.PreferredBrowser = strings.TrimSpace(browser)
	c.mu.Unlock()
}

// GetBrowserPermission returns the effective browser permission ("always", "ask", or "disabled").
// Defaults to "always" when unset.
func (c *Config) GetBrowserPermission() string {
	if c == nil {
		return "always"
	}
	c.mu.RLock()
	raw := c.BrowserPermission
	c.mu.RUnlock()
	norm, err := NormalizeBrowserPermission(raw)
	if err != nil {
		return "always"
	}
	return norm
}

// SetBrowserPermission updates the configured browser permission in a thread-safe manner.
func (c *Config) SetBrowserPermission(perm string) {
	if c == nil {
		return
	}
	c.mu.Lock()
	c.BrowserPermission = strings.ToLower(strings.TrimSpace(perm))
	c.mu.Unlock()
}

// GetProxy returns the saved native proxy configuration in a thread-safe manner.
func (c *Config) GetProxy() ProxyConfig {
	if c == nil {
		return ProxyConfig{}
	}
	c.mu.RLock()
	defer c.mu.RUnlock()
	return c.Proxy
}

// SetProxy updates the native proxy configuration in a thread-safe manner.
func (c *Config) SetProxy(p ProxyConfig) {
	if c == nil {
		return
	}
	c.mu.Lock()
	c.Proxy = p
	c.mu.Unlock()
}

// GetAccountInfo returns the cached Google account display name and email for this profile.
func (c *Config) GetAccountInfo() (name, email string) {
	if c == nil {
		return "", ""
	}
	c.mu.RLock()
	defer c.mu.RUnlock()
	return c.AccountName, c.AccountEmail
}

// SetAccountInfo updates the cached Google account display name and email.
// Returns true if either field changed.
func (c *Config) SetAccountInfo(name, email string) bool {
	if c == nil {
		return false
	}
	name = strings.TrimSpace(name)
	email = strings.TrimSpace(email)
	c.mu.Lock()
	defer c.mu.Unlock()
	if c.AccountName == name && c.AccountEmail == email {
		return false
	}
	if name != "" {
		c.AccountName = name
	}
	if email != "" {
		c.AccountEmail = email
	}
	return true
}

// GetMCPBridge returns a copy of the default MCP bridge settings in a thread-safe manner.
func (c *Config) GetMCPBridge() MCPBridgeConfig {
	if c == nil {
		return MCPBridgeConfig{}
	}
	c.mu.RLock()
	defer c.mu.RUnlock()
	cp := c.MCPBridge
	if c.MCPBridge.DefaultAgentTask != nil {
		v := *c.MCPBridge.DefaultAgentTask
		cp.DefaultAgentTask = &v
	}
	return cp
}

// SetMCPBridge updates the default MCP bridge settings in a thread-safe manner.
func (c *Config) SetMCPBridge(b MCPBridgeConfig) {
	if c == nil {
		return
	}
	c.mu.Lock()
	cp := b
	if b.DefaultAgentTask != nil {
		v := *b.DefaultAgentTask
		cp.DefaultAgentTask = &v
	}
	c.MCPBridge = cp
	c.mu.Unlock()
}

// IsRemoteEnabled returns whether remote control intake is enabled (defaults to true when unset).
func (c *Config) IsRemoteEnabled() bool {
	if c == nil {
		return true
	}
	c.mu.RLock()
	defer c.mu.RUnlock()
	if c.RemoteEnabled == nil {
		return true
	}
	return *c.RemoteEnabled
}

// SetRemoteEnabled updates whether remote control intake is enabled.
func (c *Config) SetRemoteEnabled(enabled bool) {
	if c == nil {
		return
	}
	c.mu.Lock()
	v := enabled
	c.RemoteEnabled = &v
	c.mu.Unlock()
}

// CloneConnectedFolders returns a copy of the connected folders list in a thread-safe manner.
func (c *Config) CloneConnectedFolders() []string {
	if c == nil {
		return nil
	}
	c.mu.RLock()
	defer c.mu.RUnlock()
	return append([]string(nil), c.ConnectedFolders...)
}

// FirstConnectedFolder returns the first connected folder in a thread-safe manner.
func (c *Config) FirstConnectedFolder() string {
	if c == nil {
		return ""
	}
	c.mu.RLock()
	defer c.mu.RUnlock()
	if len(c.ConnectedFolders) == 0 {
		return ""
	}
	return c.ConnectedFolders[0]
}

// AddConnectedFolder adds a connected folder if not already present (returns true if added).
func (c *Config) AddConnectedFolder(clean string) bool {
	if c == nil || clean == "" {
		return false
	}
	c.mu.Lock()
	defer c.mu.Unlock()
	for _, cur := range c.ConnectedFolders {
		if filepath.Clean(cur) == clean {
			return false
		}
	}
	c.ConnectedFolders = append(c.ConnectedFolders, clean)
	return true
}

// RemoveConnectedFolder removes a matching entry from the connected folders list.
func (c *Config) RemoveConnectedFolder(clean, raw string) bool {
	if c == nil {
		return false
	}
	c.mu.Lock()
	defer c.mu.Unlock()
	next := make([]string, 0, len(c.ConnectedFolders))
	removed := false
	for _, cur := range c.ConnectedFolders {
		if filepath.Clean(cur) == clean || cur == raw {
			removed = true
			continue
		}
		next = append(next, cur)
	}
	if !removed {
		return false
	}
	c.ConnectedFolders = next
	return true
}

// CloneMCPServers returns a copy of the MCP server configurations in a thread-safe manner.
func (c *Config) CloneMCPServers() []MCPServerConfig {
	if c == nil {
		return nil
	}
	c.mu.RLock()
	defer c.mu.RUnlock()
	out := make([]MCPServerConfig, len(c.MCPServers))
	for i, s := range c.MCPServers {
		cp := s
		if len(s.Args) > 0 {
			cp.Args = append([]string(nil), s.Args...)
		}
		if len(s.Env) > 0 {
			cp.Env = make(map[string]string, len(s.Env))
			for k, v := range s.Env {
				cp.Env[k] = v
			}
		}
		out[i] = cp
	}
	return out
}

// DetectSystemLocale detects the system locale from LC_ALL/LC_MESSAGES/LANG
// and normalizes it to a BCP-47 tag (e.g. "ru-RU", "en-US").
func DetectSystemLocale() string {
	for _, key := range []string{"LC_ALL", "LC_MESSAGES", "LANG"} {
		raw := strings.TrimSpace(os.Getenv(key))
		if raw == "" || raw == "C" || raw == "POSIX" {
			continue
		}
		if idx := strings.IndexAny(raw, ".@"); idx >= 0 {
			raw = raw[:idx]
		}
		raw = strings.ReplaceAll(raw, "_", "-")
		parts := strings.Split(raw, "-")
		if len(parts) >= 2 && parts[0] != "" && parts[1] != "" {
			return strings.ToLower(parts[0]) + "-" + strings.ToUpper(parts[1])
		}
		switch strings.ToLower(parts[0]) {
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
		}
	}
	return "en-US"
}
