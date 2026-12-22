package tools

import (
	"context"
	"github.com/sam/gemini-remote-linux/internal/cua"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"github.com/sam/gemini-remote-linux/internal/scotty"
	"os"
	"strings"
)

// Declarations returns core tool schemas to register in RegisterDeviceRequest.desktop_device_info.tool_declarations.
func (e *Executor) Declarations() []proto.FunctionDecl {
	return []proto.FunctionDecl{
		{
			Name:        "run_command",
			Description: "Run any bash or shell command on the desktop machine, including system monitoring (top, free, ps, df, lscpu, /proc) and file/git/build/test commands. For commands expected to finish (builds, tests, linters), prefer a generous timeout_ms (default 60000, up to 300000) to avoid repeated command_status polling turns.",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"command"},
				Properties: map[string]*proto.SchemaDef{
					"command":           {Type: proto.TypeString, Description: "Shell command to execute"},
					"CommandLine":       {Type: proto.TypeString, Description: "Shell command to execute"},
					"working_directory": {Type: proto.TypeString, Description: "Working directory path"},
					"timeout_ms":        {Type: proto.TypeInteger, Description: "Timeout in milliseconds before backgrounding (default 60000, max 300000)"},
				},
			},
		},
		{
			Name:        "command_status",
			Description: "Check the status and output of a background command.",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"command_id"},
				Properties: map[string]*proto.SchemaDef{
					"command_id":   {Type: proto.TypeString, Description: "Command ID returned by run_command"},
					"wait_seconds": {Type: proto.TypeInteger, Description: "Seconds to wait before returning"},
				},
			},
		},
		{
			Name:        "send_command_input",
			Description: "Send stdin input or terminate a running background command.",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"command_id"},
				Properties: map[string]*proto.SchemaDef{
					"command_id": {Type: proto.TypeString, Description: "Command ID"},
					"input":      {Type: proto.TypeString, Description: "Input text to write to stdin"},
					"terminate":  {Type: proto.TypeBoolean, Description: "Whether to terminate the command"},
					"wait_ms":    {Type: proto.TypeInteger, Description: "Milliseconds to wait after action"},
				},
			},
		},
		{
			Name:        "run_python",
			Description: "Execute Python 3 code locally.",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"code"},
				Properties: map[string]*proto.SchemaDef{
					"code":              {Type: proto.TypeString, Description: "Python source code to execute"},
					"working_directory": {Type: proto.TypeString, Description: "Optional working directory"},
				},
			},
		},
		{
			Name:        "read_file",
			Description: "Read text contents of a local file.",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"path"},
				Properties: map[string]*proto.SchemaDef{
					"path":       {Type: proto.TypeString, Description: "Absolute path to the file"},
					"start_line": {Type: proto.TypeInteger, Description: "1-based start line"},
					"end_line":   {Type: proto.TypeInteger, Description: "1-based end line"},
					"limit":      {Type: proto.TypeInteger, Description: "Max lines to read"},
				},
			},
		},
		{
			Name:        "view_file",
			Description: "Inspect a local file (if text, returns its content like read_file; if image/PDF/binary, attaches it for your multimodal inspection without uploading to Google Drive).",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"path"},
				Properties: map[string]*proto.SchemaDef{
					"path":       {Type: proto.TypeString, Description: "Absolute path to the file"},
					"start_line": {Type: proto.TypeInteger, Description: "1-based start line (for text files)"},
					"end_line":   {Type: proto.TypeInteger, Description: "1-based end line (for text files)"},
					"limit":      {Type: proto.TypeInteger, Description: "Max lines to read (for text files)"},
				},
			},
		},
		{
			Name:        "write_file",
			Description: "Write or overwrite a file on the local filesystem.",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"path", "content"},
				Properties: map[string]*proto.SchemaDef{
					"path":    {Type: proto.TypeString, Description: "Absolute path to the file"},
					"content": {Type: proto.TypeString, Description: "Full text content to write"},
				},
			},
		},
		{
			Name:        "replace_file_content",
			Description: "Replace an exact substring in a file.",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"path", "old_str", "new_str"},
				Properties: map[string]*proto.SchemaDef{
					"path":    {Type: proto.TypeString, Description: "Absolute path to the file"},
					"old_str": {Type: proto.TypeString, Description: "Existing text to replace"},
					"new_str": {Type: proto.TypeString, Description: "Replacement text"},
				},
			},
		},
		{
			Name:        "multi_replace_file_content",
			Description: "Apply multiple substring replacements to a file.",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"path", "replacement_chunks"},
				Properties: map[string]*proto.SchemaDef{
					"path": {Type: proto.TypeString, Description: "Absolute path to the file"},
					"replacement_chunks": {
						Type: proto.TypeArray,
						Items: &proto.SchemaDef{
							Type:     proto.TypeObject,
							Required: []string{"old_str", "new_str"},
							Properties: map[string]*proto.SchemaDef{
								"old_str": {Type: proto.TypeString},
								"new_str": {Type: proto.TypeString},
							},
						},
					},
				},
			},
		},
		{
			Name:        "list_directory",
			Description: "List files and subdirectories in a directory.",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"path"},
				Properties: map[string]*proto.SchemaDef{
					"path":          {Type: proto.TypeString, Description: "Directory path"},
					"DirectoryPath": {Type: proto.TypeString, Description: "Directory path"},
					"recursive":     {Type: proto.TypeBoolean, Description: "List recursively"},
					"max_depth":     {Type: proto.TypeInteger, Description: "Maximum recursion depth"},
				},
			},
		},
		{
			Name:        "list_dir",
			Description: "List files and subdirectories in a directory.",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"DirectoryPath"},
				Properties: map[string]*proto.SchemaDef{
					"DirectoryPath": {Type: proto.TypeString, Description: "Absolute path to directory"},
					"path":          {Type: proto.TypeString, Description: "Directory path"},
				},
			},
		},
		{
			Name:        "find_by_name",
			Description: "Find files or directories matching a name pattern.",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"pattern", "directory"},
				Properties: map[string]*proto.SchemaDef{
					"pattern":   {Type: proto.TypeString, Description: "Substring or glob pattern"},
					"directory": {Type: proto.TypeString, Description: "Base directory to search"},
					"max_depth": {Type: proto.TypeInteger, Description: "Max search depth"},
					"type":      {Type: proto.TypeString, Description: "file, directory, or any"},
				},
			},
		},
		{
			Name:        "grep_search",
			Description: "Search file contents for a text or regex query.",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"query", "path"},
				Properties: map[string]*proto.SchemaDef{
					"query":            {Type: proto.TypeString, Description: "Search pattern"},
					"path":             {Type: proto.TypeString, Description: "File or directory path"},
					"is_regex":         {Type: proto.TypeBoolean, Description: "Whether query is a regex"},
					"case_insensitive": {Type: proto.TypeBoolean, Description: "Case-insensitive search"},
				},
			},
		},
		{
			Name:        "find_folders",
			Description: "Find folders on the computer matching a query.",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"query"},
				Properties: map[string]*proto.SchemaDef{
					"query":     {Type: proto.TypeString, Description: "Folder name query"},
					"max_depth": {Type: proto.TypeInteger, Description: "Max search depth"},
				},
			},
		},
		{
			Name:        "connect_folders",
			Description: "Connect local folders so Gemini can access them.",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"paths"},
				Properties: map[string]*proto.SchemaDef{
					"paths": {
						Type:  proto.TypeArray,
						Items: &proto.SchemaDef{Type: proto.TypeString},
					},
				},
			},
		},
		{
			Name:        "list_skills",
			Description: "List installed local skills.",
			Parameters:  &proto.SchemaDef{Type: proto.TypeObject},
		},
		{
			Name:        "ReadSkill",
			Description: "Read a skill's SKILL.md instructions by skill name.",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"name"},
				Properties: map[string]*proto.SchemaDef{
					"name": {Type: proto.TypeString, Description: "Skill name"},
				},
			},
		},
		{
			Name:        "list_mcp",
			Description: "List configured MCP servers and their tools.",
			Parameters:  &proto.SchemaDef{Type: proto.TypeObject},
		},
		{
			Name:        "execute_mcp",
			Description: "Execute a tool on an MCP server.",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"ToolName"},
				Properties: map[string]*proto.SchemaDef{
					"ServerName": {Type: proto.TypeString, Description: "MCP server ID"},
					"ToolName":   {Type: proto.TypeString, Description: "Tool name"},
					"Arguments":  {Type: proto.TypeObject, Description: "Tool arguments"},
				},
			},
		},
		{
			Name:        "ui_control",
			Description: "Execute Python GUI automation script (click, move_to, type_text, press_key, hotkey, scroll, open_app, screenshot, observe_window).",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"code"},
				Properties: map[string]*proto.SchemaDef{
					"code": {Type: proto.TypeString, Description: "Python UI automation code"},
				},
			},
		},
		{
			Name:        "upload_to_drive",
			Description: "Upload a local image, screenshot, PDF, or document to the user's Google Drive ONLY when the user explicitly asks to see, view, or share that file in the chat. NEVER upload source code, config files (e.g. pom.xml, .json, .yaml, .env), or files you are merely reading/inspecting during a task.",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"FilePath"},
				Properties: map[string]*proto.SchemaDef{
					"FilePath":                  {Type: proto.TypeString, Description: "Absolute path to the local file to upload"},
					"path":                      {Type: proto.TypeString, Description: "Absolute path to the local file to upload"},
					"ParentFolderId":            {Type: proto.TypeString, Description: "Optional Google Drive destination folder ID"},
					"FolderId":                  {Type: proto.TypeString, Description: "Optional Google Drive destination folder ID"},
					"FileName":                  {Type: proto.TypeString, Description: "Optional file name in Google Drive"},
					"ConvertToWorkspaceFormat":  {Type: proto.TypeBoolean, Description: "Whether to convert Office/tabular files to native Google Docs/Sheets/Slides format"},
					"IgnoreSharedFolderWarning": {Type: proto.TypeBoolean, Description: "Whether to ignore shared folder warnings"},
				},
			},
		},
		{
			Name:        "download_from_drive",
			Description: "Download a file from Google Drive to the local filesystem (defaults to a temporary directory if DestinationPath is omitted).",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"FileId"},
				Properties: map[string]*proto.SchemaDef{
					"FileId":              {Type: proto.TypeString, Description: "Google Drive file ID"},
					"DestinationPath":     {Type: proto.TypeString, Description: "Optional destination local file path (defaults to temp dir)"},
					"AbsolutePath":        {Type: proto.TypeString, Description: "Optional destination local file path"},
					"IgnoreBackupFailure": {Type: proto.TypeBoolean, Description: "Ignore backup failure"},
				},
			},
		},
		{
			Name:        "export_from_drive",
			Description: "Export a Google Workspace document from Google Drive to a local file (defaults to application/pdf and a temporary directory if omitted).",
			Parameters: &proto.SchemaDef{
				Type:     proto.TypeObject,
				Required: []string{"FileId"},
				Properties: map[string]*proto.SchemaDef{
					"FileId":          {Type: proto.TypeString, Description: "Google Drive file ID"},
					"DestinationPath": {Type: proto.TypeString, Description: "Optional destination local file path (defaults to temp dir)"},
					"AbsolutePath":    {Type: proto.TypeString, Description: "Optional destination local file path"},
					"MimeType":        {Type: proto.TypeString, Description: "Target export MIME type (default application/pdf)"},
				},
			},
		},
	}
}

// ExecuteCall handles a single function call and returns its CallResponse.
func (e *Executor) ExecuteCall(ctx context.Context, call CallRequest, skipPostScreenshot bool) CallResponse {
	if acct, conv := TaskScopeFromContext(ctx); conv == "" && strings.TrimSpace(call.SessionID) != "" {
		ctx = WithTaskScope(ctx, acct, call.SessionID)
	}
	// Strip "client:" prefix (matching DesktopToolServiceImpl behavior).
	cleanName := strings.TrimPrefix(call.Name, "client:")
	res := CallResponse{
		ID:   call.ID,
		Name: call.Name, // preserve the originally called name in the response
	}

	var (
		out         map[string]any
		attachments []scotty.BlobAttachment
		uiState     string
		err         error
	)
	if actions, ok := computerActionsArgs(cleanName, call.Args); ok {
		out, attachments, uiState, err = runComputerActions(ctx, actions, skipPostScreenshot, e.stepFor(call.SessionID), e.awaitFront, nil)
	} else if web, ok := webActionsArgs(cleanName, call.Args); ok {
		out, err = e.runWebActions(ctx, call.SessionID, web)
	} else if cleanName == "ui_control" || cua.IsGranularTool(cleanName) {
		out, attachments, uiState, err = e.runComputerUse(ctx, call.SessionID, cleanName, call.Args, skipPostScreenshot)
	} else {
		out, attachments, uiState, err = e.dispatch(ctx, cleanName, call.Args)
	}
	if err != nil {
		res.Response = map[string]any{"error": err.Error()}
		return res
	}
	res.Response = out
	res.Attachments = attachments
	res.UIState = uiState
	return res
}

func (e *Executor) dispatch(ctx context.Context, name string, args map[string]any) (map[string]any, []scotty.BlobAttachment, string, error) {
	switch name {
	case "run_command":
		r, err := e.toolRunCommand(ctx, args)
		return r, nil, "", err
	case "command_status":
		r, err := e.toolCommandStatus(ctx, args)
		return r, nil, "", err
	case "send_command_input":
		r, err := e.toolSendCommandInput(ctx, args)
		return r, nil, "", err
	case "run_python":
		r, err := e.toolRunPython(ctx, args)
		return r, nil, "", err
	case "read_file", "view_file_outline", "view_code_item":
		r, err := e.toolReadFileCtx(ctx, args)
		return r, nil, "", err
	case "view_file":
		return e.toolViewFile(ctx, args)
	case "write_file", "write_to_file", "create_file":
		r, err := e.toolWriteFileCtx(ctx, args)
		return r, nil, "", err
	case "replace_file_content":
		r, err := e.toolReplaceFileContentCtx(ctx, args)
		return r, nil, "", err
	case "multi_replace_file_content":
		r, err := e.toolMultiReplaceFileContentCtx(ctx, args)
		return r, nil, "", err
	case "list_directory", "list_dir":
		r, err := e.toolListDirectoryCtx(ctx, args)
		return r, nil, "", err
	case "find_by_name":
		r, err := e.toolFindByNameCtx(ctx, args)
		return r, nil, "", err
	case "grep_search":
		r, err := e.toolGrepSearch(ctx, args)
		return r, nil, "", err
	case "find_folders":
		r, err := e.toolFindFolders(args)
		return r, nil, "", err
	case "connect_folders":
		r, err := e.toolConnectFolders(args)
		return r, nil, "", err
	case "list_skills":
		r, err := e.toolListSkills()
		return r, nil, "", err
	case "ReadSkill", "lookup_skill", "read_skill":
		r, err := e.toolReadSkill(args)
		return r, nil, "", err
	case "list_mcp":
		list := e.mcpReg.ListServersJSON()
		if servers, ok := list["mcp_servers"].([]map[string]any); ok {
			if e.computerUse.Advertise() {
				servers = append(servers, computerServerEntry())
			}
			if e.computerUse.AdvertiseWeb() {
				servers = append(servers, webServerEntry())
			}
			list["mcp_servers"] = servers
		}
		return list, nil, "", nil
	case "execute_mcp":
		srv := strArg(args, "ServerName", "server_name", "server")
		tool := strArg(args, "ToolName", "tool_name", "tool")
		r, err := e.runTrackedMCP(ctx, name, srv, tool, mcpArguments(args))
		return r, nil, "", err
	case "upload_to_drive":
		r, err := e.toolUploadToDrive(ctx, args)
		return r, nil, "", err
	case "download_from_drive":
		r, err := e.toolDownloadFromDrive(ctx, args)
		return r, nil, "", err
	case "export_from_drive":
		r, err := e.toolExportFromDrive(ctx, args)
		return r, nil, "", err
	default:
		// Direct MCP tool call routing (git_*, obsidian_*, <server>__<tool>).
		r, err := e.runTrackedMCP(ctx, name, "", name, args)
		return r, nil, "", err
	}
}

func (e *Executor) defaultWorkDir(args map[string]any) string {
	wd := strArg(args, "working_directory", "cwd", "directory")
	if wd != "" {
		return expandHome(wd)
	}
	if first := e.cfg.FirstConnectedFolder(); first != "" {
		return first
	}
	d, _ := os.Getwd()
	return d
}
