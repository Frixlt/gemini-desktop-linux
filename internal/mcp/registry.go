package mcp

import (
	"bytes"
	"context"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"sync"
	"sync/atomic"
)

// BundledServer declares an MCP server to include in DesktopDeviceInfo.bundled_mcp_servers.
type BundledServer struct {
	ServerID         string
	DisplayName      string
	Instruction      string
	Enabled          bool
	ToolDeclarations []proto.FunctionDecl
}

type stdioSessionFlight struct {
	done   chan struct{}
	cancel context.CancelFunc
	sess   *mcpStdioSession
	err    error
}

// Registry manages built-in (git, obsidian) and external stdio MCP servers and dispatches calls to them.
type Registry struct {
	mu            sync.RWMutex
	cfg           *config.Config
	servers       map[string]*BundledServer
	reqSeq        atomic.Int64
	stdioMu       sync.Mutex
	stdioSessions map[string]*mcpStdioSession
	stdioStarting map[string]*stdioSessionFlight
	closeGen      uint64
}

func NewRegistry(cfg *config.Config) *Registry {
	r := &Registry{
		cfg:           cfg,
		servers:       make(map[string]*BundledServer),
		stdioSessions: make(map[string]*mcpStdioSession),
		stdioStarting: make(map[string]*stdioSessionFlight),
	}
	r.reload()
	return r
}

// Close terminates all open external stdio MCP sessions and any in-flight session initializations.
func (r *Registry) Close() {
	r.stdioMu.Lock()
	r.closeGen++
	sessions := r.stdioSessions
	r.stdioSessions = make(map[string]*mcpStdioSession)
	flights := make([]*stdioSessionFlight, 0, len(r.stdioStarting))
	for _, fl := range r.stdioStarting {
		flights = append(flights, fl)
	}
	r.stdioMu.Unlock()
	for _, fl := range flights {
		if fl.cancel != nil {
			fl.cancel()
		}
	}
	for _, sess := range sessions {
		sess.close()
	}
}

func (r *Registry) reload() {
	nextServers := make(map[string]*BundledServer)
	hasLocalSubagent := false
	for _, sc := range r.cfg.CloneMCPServers() {
		if sc.ServerID == "local-subagent" {
			hasLocalSubagent = true
		}
		if !sc.Enabled {
			continue
		}
		switch sc.ServerID {
		case "git":
			nextServers["git"] = &BundledServer{
				ServerID:         "git",
				DisplayName:      nonEmpty(sc.DisplayName, "Git"),
				Instruction:      nonEmpty(sc.Instruction, "Inspect and manage local Git repositories."),
				Enabled:          true,
				ToolDeclarations: gitToolDeclarations(),
			}
		case "obsidian":
			nextServers["obsidian"] = &BundledServer{
				ServerID:         "obsidian",
				DisplayName:      nonEmpty(sc.DisplayName, "Obsidian"),
				Instruction:      nonEmpty(sc.Instruction, "Read, search, and update local Markdown notes."),
				Enabled:          true,
				ToolDeclarations: obsidianToolDeclarations(),
			}
		default:
			decls := r.probeExternalMCPTools(sc)
			nextServers[sc.ServerID] = &BundledServer{
				ServerID:         sc.ServerID,
				DisplayName:      nonEmpty(sc.DisplayName, sc.ServerID),
				Instruction:      sc.Instruction,
				Enabled:          true,
				ToolDeclarations: decls,
			}
		}
	}

	// По умолчанию подключаем встроенный MCP-мост `gemini-remote mcp-serve` как `local-subagent`,
	// чтобы родительские агенты могли запускать дочерних агентов с доступом к локальному ПК с 1-го хода.
	if !hasLocalSubagent {
		if sc, ok := defaultLocalSubagentConfig(); ok {
			if decls := r.probeExternalMCPTools(sc); len(decls) > 0 {
				nextServers[sc.ServerID] = &BundledServer{
					ServerID:         sc.ServerID,
					DisplayName:      sc.DisplayName,
					Instruction:      sc.Instruction,
					Enabled:          true,
					ToolDeclarations: decls,
				}
			}
		}
	}

	r.mu.Lock()
	r.servers = nextServers
	r.mu.Unlock()
}

func defaultLocalSubagentConfig() (config.MCPServerConfig, bool) {
	exe, err := os.Executable()
	if err != nil || exe == "" {
		return config.MCPServerConfig{}, false
	}
	base := filepath.Base(exe)
	if base != "gemini-remote" {
		return config.MCPServerConfig{}, false
	}
	args := []string{"mcp-serve"}
	if profile := config.ActiveProfile(); profile != "" {
		args = []string{"--profile", profile, "mcp-serve"}
	}
	return config.MCPServerConfig{
		ServerID:    "local-subagent",
		DisplayName: "Local Subagent",
		Instruction: "Spawn and manage local-PC Gemini subagents with full client:* access. Use gemini_remote_run (and gemini_remote_wait) instead of invoke_subagent whenever a subagent needs local files or shell commands on this PC.",
		Command:     exe,
		Args:        args,
		Enabled:     true,
	}, true
}

// BundledServers returns the list of BundledMcpServer entries to register.
func (r *Registry) BundledServers() []BundledServer {
	r.mu.RLock()
	defer r.mu.RUnlock()

	keys := make([]string, 0, len(r.servers))
	for k := range r.servers {
		keys = append(keys, k)
	}
	sort.Strings(keys)

	out := make([]BundledServer, 0, len(keys))
	for _, k := range keys {
		out = append(out, *r.servers[k])
	}
	return out
}

// ListServersJSON returns a map representation suitable for the list_mcp tool response.
func (r *Registry) ListServersJSON() map[string]any {
	servers := r.BundledServers()
	items := make([]map[string]any, 0, len(servers))
	for _, s := range servers {
		tools := make([]string, 0, len(s.ToolDeclarations))
		schemas := make([]map[string]any, 0, len(s.ToolDeclarations))
		for _, t := range s.ToolDeclarations {
			tools = append(tools, t.Name)
			entry := map[string]any{
				"name": t.Name,
			}
			if t.Description != "" {
				entry["description"] = t.Description
			}
			if t.Parameters != nil {
				entry["parameters"] = t.Parameters
			}
			schemas = append(schemas, entry)
		}
		items = append(items, map[string]any{
			"server_id":    s.ServerID,
			"display_name": s.DisplayName,
			"instruction":  s.Instruction,
			"enabled":      s.Enabled,
			"tools":        tools,
			"tool_schemas": schemas,
		})
	}
	return map[string]any{"mcp_servers": items}
}

const (
	maxGitOutputBytes          = 512 * 1024
	maxGitLogCount             = 200
	maxObsidianSearchFileBytes = 2 * 1024 * 1024
)

type cappedOutputBuffer struct {
	mu        sync.Mutex
	buf       bytes.Buffer
	maxBytes  int
	truncated bool
}

func (b *cappedOutputBuffer) Write(p []byte) (int, error) {
	b.mu.Lock()
	defer b.mu.Unlock()
	if b.maxBytes <= 0 {
		return b.buf.Write(p)
	}
	rem := b.maxBytes - b.buf.Len()
	if rem > 0 {
		if len(p) <= rem {
			_, _ = b.buf.Write(p)
		} else {
			_, _ = b.buf.Write(p[:rem])
			b.truncated = true
		}
	} else if len(p) > 0 {
		b.truncated = true
	}
	return len(p), nil
}

func (b *cappedOutputBuffer) String() string {
	b.mu.Lock()
	defer b.mu.Unlock()
	s := b.buf.String()
	if b.truncated {
		return s + "\n...[output truncated]"
	}
	return s
}

func expandHomePath(p string) string {
	if p == "~" {
		if home, err := os.UserHomeDir(); err == nil {
			return home
		}
		return p
	}
	if strings.HasPrefix(p, "~/") {
		if home, err := os.UserHomeDir(); err == nil {
			return filepath.Join(home, p[2:])
		}
	}
	return p
}

// Execute invokes a built-in or external MCP tool.
func (r *Registry) Execute(ctx context.Context, serverID, toolName string, args map[string]any) (map[string]any, error) {
	if serverID == "" {
		// Infer the server automatically from the tool name.
		if strings.HasPrefix(toolName, "git_") {
			serverID = "git"
		} else if strings.HasPrefix(toolName, "obsidian_") {
			serverID = "obsidian"
		} else if strings.HasPrefix(toolName, "gemini_remote_") {
			serverID = "local-subagent"
		} else if parts := strings.SplitN(toolName, "__", 2); len(parts) == 2 {
			serverID = parts[0]
			toolName = parts[1]
		}
	}

	switch serverID {
	case "git":
		return r.execGitTool(ctx, toolName, args)
	case "obsidian":
		return r.execObsidianTool(ctx, toolName, args)
	default:
		explicitlyConfigured := false
		for _, sc := range r.cfg.CloneMCPServers() {
			if sc.ServerID == serverID {
				explicitlyConfigured = true
				if !sc.Enabled {
					return nil, fmt.Errorf("cannot execute disabled MCP server: %s", serverID)
				}
				if sc.Command != "" {
					return r.callExternalMCP(ctx, sc, toolName, args)
				}
			}
		}
		if serverID == "local-subagent" && !explicitlyConfigured {
			if sc, ok := defaultLocalSubagentConfig(); ok {
				return r.callExternalMCP(ctx, sc, toolName, args)
			}
		}
		return nil, fmt.Errorf("unknown MCP server or tool: server=%q tool=%q", serverID, toolName)
	}
}

func (r *Registry) resolveGitRepoPath(toolName string, args map[string]any) (string, error) {
	folders := r.cfg.CloneConnectedFolders()
	if len(folders) == 0 {
		return "", fmt.Errorf("cannot run git tool because ConnectedFolders is not configured")
	}
	repo := ""
	// In git_log/git_show, "path" is a file/directory filter parameter (official 1.153 schema),
	// so exclude it from repo_path aliases to avoid conflicts.
	repoKeys := []string{"repo_path", "repository", "working_directory"}
	if toolName != "git_log" && toolName != "git_show" {
		repoKeys = append(repoKeys, "path")
	}
	for _, k := range repoKeys {
		if v, ok := args[k].(string); ok && strings.TrimSpace(v) != "" {
			repo = strings.TrimSpace(v)
			break
		}
	}
	if repo == "" {
		repo = folders[0]
	}
	if strings.IndexByte(repo, 0) != -1 {
		return "", fmt.Errorf("invalid repo_path")
	}
	absRepo, err := filepath.Abs(expandHomePath(repo))
	if err != nil {
		return "", fmt.Errorf("failed to resolve repo_path: %w", err)
	}
	allowed := false
	for _, folder := range folders {
		if strings.TrimSpace(folder) == "" {
			continue
		}
		if isWithinRoot(expandHomePath(folder), absRepo) {
			allowed = true
			break
		}
	}
	if !allowed {
		return "", fmt.Errorf("cannot access Git repository outside connected folders: %s", repo)
	}
	if resolved, err := filepath.EvalSymlinks(absRepo); err == nil {
		return resolved, nil
	}
	return absRepo, nil
}

func validateGitRefArg(name, val string) (string, error) {
	trimmed := strings.TrimSpace(val)
	if trimmed == "" {
		return "", fmt.Errorf("%s parameter is required", name)
	}
	if strings.IndexByte(val, 0) != -1 || strings.HasPrefix(trimmed, "-") || strings.HasPrefix(val, "-") {
		return "", fmt.Errorf("option flags (-) are not allowed in %s parameter: %q", name, val)
	}
	return trimmed, nil
}

func validateGitPathFilter(val string) (string, error) {
	trimmed := strings.TrimSpace(val)
	if trimmed == "" {
		return "", nil
	}
	if strings.IndexByte(val, 0) != -1 || strings.HasPrefix(trimmed, "-") || strings.HasPrefix(val, "-") {
		return "", fmt.Errorf("invalid path parameter: %q", val)
	}
	cleaned := filepath.Clean(trimmed)
	if filepath.IsAbs(cleaned) || cleaned == ".." || strings.HasPrefix(cleaned, ".."+string(os.PathSeparator)) {
		return "", fmt.Errorf("path parameter pointing outside the repository is not allowed: %q", val)
	}
	return cleaned, nil
}
