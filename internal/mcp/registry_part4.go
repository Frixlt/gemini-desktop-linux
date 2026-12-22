package mcp

import (
	"context"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"strings"
)

// CallOnce는 설정에 없는 내장 도우미의 도구를 부른다. 보낸 뒤 끊기면 다시 부르지 않는다.
func (r *Registry) CallOnce(ctx context.Context, sc config.MCPServerConfig, toolName string, args map[string]any) (map[string]any, error) {
	return r.stdioRPC(ctx, sc, "tools/call", map[string]any{"name": toolName, "arguments": args}, true)
}

// CloseStdio는 이 도우미가 켜져 있으면 끈다.
func (r *Registry) CloseStdio(serverID string) {
	r.stdioMu.Lock()
	sess := r.stdioSessions[serverID]
	delete(r.stdioSessions, serverID)
	r.stdioMu.Unlock()
	if sess != nil {
		sess.close()
	}
}

func (r *Registry) runStdioRPC(ctx context.Context, sc config.MCPServerConfig, method string, params map[string]any) (map[string]any, error) {
	return r.stdioRPC(ctx, sc, method, params, false)
}

func (r *Registry) stdioRPC(ctx context.Context, sc config.MCPServerConfig, method string, params map[string]any, once bool) (map[string]any, error) {
	serverKey := sc.ServerID
	if serverKey == "" {
		serverKey = sc.Command
	}

	var lastErr error
	for attempt := 0; attempt < 2; attempt++ {
		sess, err := r.getOrCreateStdioSession(ctx, sc)
		if err != nil {
			return nil, err
		}

		reqID := r.reqSeq.Add(1) + 10
		res, rpcErr, err := sess.call(ctx, reqID, method, params)
		if err != nil {
			sess.close()
			r.evictStdioSession(serverKey, sess)
			if ctx.Err() != nil || once {
				return nil, err
			}
			lastErr = err
			continue
		}

		if rpcErr != nil {
			return map[string]any{"error": rpcErr}, nil
		}
		return res, nil
	}
	return nil, lastErr
}

func gitToolDeclarations() []proto.FunctionDecl {
	repoProp := map[string]*proto.SchemaDef{
		"repo_path": {Type: proto.TypeString, Description: "Absolute path to the Git repository"},
	}
	return []proto.FunctionDecl{
		{
			Name:        "git_status",
			Description: "Show the working tree status of a Git repository.",
			Parameters:  &proto.SchemaDef{Type: proto.TypeObject, Properties: repoProp},
		},
		{
			Name:        "git_diff",
			Description: "Show changes between commits or working tree.",
			Parameters: &proto.SchemaDef{
				Type: proto.TypeObject,
				Properties: map[string]*proto.SchemaDef{
					"repo_path": {Type: proto.TypeString, Description: "Repository path"},
					"staged":    {Type: proto.TypeBoolean, Description: "Show staged changes"},
					"target":    {Type: proto.TypeString, Description: "Optional revision or path"},
				},
			},
		},
		{
			Name:        "git_log",
			Description: "Show commit logs.",
			Parameters: &proto.SchemaDef{
				Type: proto.TypeObject,
				Properties: map[string]*proto.SchemaDef{
					"repo_path": {Type: proto.TypeString, Description: "Absolute path to the git repository root"},
					"limit":     {Type: proto.TypeInteger, Description: "Maximum number of commits to return (default 15)"},
					"max_count": {Type: proto.TypeInteger, Description: "Alias of limit"},
					"path":      {Type: proto.TypeString, Description: "Optional file or directory path to filter commits"},
				},
			},
		},
		{
			Name:        "git_show",
			Description: "Show commit details or object content.",
			Parameters: &proto.SchemaDef{
				Type: proto.TypeObject,
				Properties: map[string]*proto.SchemaDef{
					"repo_path": {Type: proto.TypeString, Description: "Absolute path to the git repository root"},
					"commit":    {Type: proto.TypeString, Description: "Commit hash, ref, or <rev>:<path> object to show (default HEAD)"},
					"revision":  {Type: proto.TypeString, Description: "Alias of commit"},
					"path":      {Type: proto.TypeString, Description: "Optional file or directory path to restrict commit output to"},
				},
			},
		},
		{
			Name:        "git_branch",
			Description: "List branches in the repository.",
			Parameters:  &proto.SchemaDef{Type: proto.TypeObject, Properties: repoProp},
		},
		{
			Name:        "git_checkout",
			Description: "Switch branches or restore working tree files.",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"branch"},
				Properties: map[string]*proto.SchemaDef{
					"repo_path": {Type: proto.TypeString, Description: "Repository path"},
					"branch":    {Type: proto.TypeString, Description: "Branch name to checkout"},
				},
			},
		},
		{
			Name:        "git_commit",
			Description: "Record staged changes to the repository with a commit message.",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"message"},
				Properties: map[string]*proto.SchemaDef{
					"repo_path": {Type: proto.TypeString, Description: "Repository path"},
					"message":   {Type: proto.TypeString, Description: "Commit message"},
				},
			},
		},
		{
			Name:        "git_push",
			Description: "Push local commits to a remote repository (runs locally without the run_command network policy block).",
			Parameters: &proto.SchemaDef{
				Type: proto.TypeObject,
				Properties: map[string]*proto.SchemaDef{
					"repo_path":    {Type: proto.TypeString, Description: "Repository path"},
					"remote":       {Type: proto.TypeString, Description: "Remote name (defaults to origin when branch is specified, or current tracking remote)"},
					"branch":       {Type: proto.TypeString, Description: "Branch name to push"},
					"set_upstream": {Type: proto.TypeBoolean, Description: "Pass -u to set the upstream tracking branch"},
				},
			},
		},
	}
}

func obsidianToolDeclarations() []proto.FunctionDecl {
	return []proto.FunctionDecl{
		{
			Name:        "obsidian_list_notes",
			Description: "List Markdown notes in the Obsidian vault.",
			Parameters: &proto.SchemaDef{
				Type: proto.TypeObject,
				Properties: map[string]*proto.SchemaDef{
					"vault_path": {Type: proto.TypeString, Description: "Optional vault root path"},
				},
			},
		},
		{
			Name:        "obsidian_read_note",
			Description: "Read a Markdown note from the Obsidian vault.",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"note_path"},
				Properties: map[string]*proto.SchemaDef{
					"note_path":  {Type: proto.TypeString, Description: "Relative path to the note"},
					"vault_path": {Type: proto.TypeString, Description: "Optional vault root path"},
				},
			},
		},
		{
			Name:        "obsidian_write_note",
			Description: "Create or overwrite a Markdown note in the Obsidian vault.",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"note_path", "content"},
				Properties: map[string]*proto.SchemaDef{
					"note_path":  {Type: proto.TypeString, Description: "Relative path to the note"},
					"content":    {Type: proto.TypeString, Description: "Markdown content"},
					"vault_path": {Type: proto.TypeString, Description: "Optional vault root path"},
				},
			},
		},
		{
			Name:        "obsidian_search_notes",
			Description: "Search Markdown notes in the Obsidian vault.",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"query"},
				Properties: map[string]*proto.SchemaDef{
					"query":      {Type: proto.TypeString, Description: "Search query"},
					"vault_path": {Type: proto.TypeString, Description: "Optional vault root path"},
				},
			},
		},
	}
}

func nonEmpty(v, fallback string) string {
	if strings.TrimSpace(v) != "" {
		return v
	}
	return fallback
}
