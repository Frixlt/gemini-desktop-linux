package config

import (
	"fmt"
	"net/http"
	"net/url"
	"os"
	"regexp"
	"strings"
	"sync"

	"golang.org/x/net/http/httpproxy"
)

// ProxyConfig stores native proxy settings persisted in config.json.
// Supported URL schemes: socks5://, socks5h://, http://, https://
// (including optional user:pass@ credentials).
type ProxyConfig struct {
	Enabled bool   `json:"enabled"`
	URL     string `json:"url,omitempty"`
	NoProxy string `json:"no_proxy,omitempty"`
}

var (
	proxyMu       sync.RWMutex
	activeProxy   ProxyConfig
	activeProxyFn func(*url.URL) (*url.URL, error)

	proxyUserinfoRe = regexp.MustCompile(`([a-zA-Z][a-zA-Z0-9+.-]*://)[^/\s]+@`)
)

func sanitizeCredentialText(s string) string {
	return proxyUserinfoRe.ReplaceAllString(s, "${1}[redacted]@")
}

// RedactProxyURL returns a display-safe proxy URL with any userinfo password redacted.
func RedactProxyURL(raw string) string {
	trimmed := strings.TrimSpace(raw)
	if trimmed == "" {
		return ""
	}
	u, err := url.Parse(trimmed)
	if err != nil {
		return sanitizeCredentialText(trimmed)
	}
	if u.User != nil {
		return u.Redacted()
	}
	return u.String()
}

// NormalizeProxyURL validates and normalizes a proxy URL string.
// Empty string is allowed (represents no proxy).
func NormalizeProxyURL(raw string) (string, error) {
	trimmed := strings.TrimSpace(raw)
	if trimmed == "" {
		return "", nil
	}
	u, err := url.Parse(trimmed)
	if err != nil {
		return "", fmt.Errorf("invalid proxy URL: %s", sanitizeCredentialText(err.Error()))
	}
	scheme := strings.ToLower(u.Scheme)
	switch scheme {
	case "socks5", "socks5h", "http", "https":
	default:
		return "", fmt.Errorf("unsupported proxy scheme %q (use socks5://, socks5h://, http://, or https://)", u.Scheme)
	}
	if strings.TrimSpace(u.Host) == "" {
		return "", fmt.Errorf("proxy URL must include host:port")
	}
	u.Scheme = scheme
	return u.String(), nil
}

// buildProxyFunc builds a URL-level proxy resolver for a given ProxyConfig.
// If cfg.Enabled is false or cfg.URL is empty, it returns nil (meaning fall back to env).
func buildProxyFunc(cfg ProxyConfig) (func(*url.URL) (*url.URL, error), error) {
	if !cfg.Enabled {
		return nil, nil
	}
	norm, err := NormalizeProxyURL(cfg.URL)
	if err != nil {
		return nil, err
	}
	if norm == "" {
		return nil, nil
	}
	hc := &httpproxy.Config{
		HTTPProxy:  norm,
		HTTPSProxy: norm,
		NoProxy:    strings.TrimSpace(cfg.NoProxy),
	}
	return hc.ProxyFunc(), nil
}

// SetActiveProxy updates the process-wide proxy configuration used by all outbound HTTP clients.
func SetActiveProxy(cfg ProxyConfig) error {
	fn, err := buildProxyFunc(cfg)
	if err != nil {
		return err
	}
	if norm, nerr := NormalizeProxyURL(cfg.URL); nerr == nil {
		cfg.URL = norm
	}
	cfg.NoProxy = strings.TrimSpace(cfg.NoProxy)
	proxyMu.Lock()
	activeProxy = cfg
	activeProxyFn = fn
	proxyMu.Unlock()
	return nil
}

// ActiveProxy returns the current process-wide ProxyConfig.
func ActiveProxy() ProxyConfig {
	proxyMu.RLock()
	defer proxyMu.RUnlock()
	return activeProxy
}

// EnvProxySummary returns a short redacted description of any proxy configured via environment variables.
func EnvProxySummary() string {
	for _, key := range []string{"HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy", "HTTP_PROXY", "http_proxy"} {
		if v := strings.TrimSpace(os.Getenv(key)); v != "" {
			return RedactProxyURL(v)
		}
	}
	return ""
}

// envProxyFunc builds a proxy resolver from HTTP_PROXY, HTTPS_PROXY, NO_PROXY, and ALL_PROXY.
func envProxyFunc() func(*url.URL) (*url.URL, error) {
	cfg := httpproxy.FromEnvironment()
	allProxy := strings.TrimSpace(os.Getenv("ALL_PROXY"))
	if allProxy == "" {
		allProxy = strings.TrimSpace(os.Getenv("all_proxy"))
	}
	if allProxy != "" {
		if cfg.HTTPProxy == "" {
			cfg.HTTPProxy = allProxy
		}
		if cfg.HTTPSProxy == "" {
			cfg.HTTPSProxy = allProxy
		}
	}
	return cfg.ProxyFunc()
}

// ProxyFunc returns a dynamic http.Transport.Proxy callback.
// When native proxy is enabled in config, it routes requests through the configured proxy;
// otherwise it honors standard environment variables (HTTP_PROXY/HTTPS_PROXY/ALL_PROXY/NO_PROXY).
func ProxyFunc() func(*http.Request) (*url.URL, error) {
	return func(req *http.Request) (*url.URL, error) {
		if req == nil || req.URL == nil {
			return nil, nil
		}
		proxyMu.RLock()
		fn := activeProxyFn
		proxyMu.RUnlock()
		if fn != nil {
			return fn(req.URL)
		}
		return envProxyFunc()(req.URL)
	}
}

// ProxyFuncFor returns a standalone http.Transport.Proxy callback for testing a specific ProxyConfig.
func ProxyFuncFor(cfg ProxyConfig) (func(*http.Request) (*url.URL, error), error) {
	fn, err := buildProxyFunc(cfg)
	if err != nil {
		return nil, err
	}
	return func(req *http.Request) (*url.URL, error) {
		if req == nil || req.URL == nil {
			return nil, nil
		}
		if fn != nil {
			return fn(req.URL)
		}
		return envProxyFunc()(req.URL)
	}, nil
}
