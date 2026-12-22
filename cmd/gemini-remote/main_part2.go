package main

import (
	"bufio"
	"context"
	"encoding/json"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/auth"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/daemon"
	"github.com/sam/gemini-remote-linux/internal/mcp"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"github.com/sam/gemini-remote-linux/internal/robin"
	"github.com/sam/gemini-remote-linux/internal/swarm"
	"github.com/sam/gemini-remote-linux/internal/tools"
	"os"
	"strconv"
	"strings"
	"time"
)

func handleService(args []string) {
	if len(args) == 0 {
		fatalf("usage: gemini-remote service [install|uninstall|status]")
	}
	switch args[0] {
	case "install":
		p, err := daemon.InstallSystemdUserService()
		if err != nil {
			fatalf("failed to install service: %v", err)
		}
		fmt.Println("Installed and started systemd user service:", p)
	case "uninstall":
		if err := daemon.UninstallSystemdUserService(); err != nil {
			fatalf("failed to uninstall service: %v", err)
		}
		fmt.Println("Removed systemd user service")
	case "status":
		out, _ := daemon.StatusSystemdUserService()
		fmt.Println(out)
	default:
		fatalf("usage: gemini-remote service [install|uninstall|status]")
	}
}

func handleChats(ctx context.Context, cfg *config.Config, authMgr *auth.Manager, args []string) {
	limit := int32(20)
	for i := 0; i < len(args); i++ {
		if (args[i] == "--limit" || args[i] == "-n") && i+1 < len(args) {
			if n, err := strconv.Atoi(args[i+1]); err == nil && n > 0 {
				limit = int32(n)
			}
			i++
		}
	}
	robinCli := robin.NewClient(cfg, authMgr, nil, nil)
	res, err := robinCli.ListConversations(ctx, limit, "")
	if err != nil {
		fatalf("failed to list conversations: %v", err)
	}
	if len(res.Conversations) == 0 {
		fmt.Println("No conversations found.")
		return
	}
	for i, c := range res.Conversations {
		pin := ""
		if c.Pinned {
			pin = " [pinned]"
		}
		ts := ""
		if c.TimestampUnix > 0 {
			ts = time.Unix(c.TimestampUnix, 0).Format("2006-01-02 15:04")
		}
		fmt.Printf("[%2d] %s  %-16s  %s%s\n", i+1, c.ConversationID, ts, c.Title, pin)
	}
}

func handleHistory(ctx context.Context, cfg *config.Config, authMgr *auth.Manager, args []string) {
	if len(args) < 1 {
		fatalf("usage: gemini-remote history <conversation_id> [--limit N]")
	}
	convID := args[0]
	limit := int32(20)
	for i := 1; i < len(args); i++ {
		if (args[i] == "--limit" || args[i] == "-n") && i+1 < len(args) {
			if n, err := strconv.Atoi(args[i+1]); err == nil && n > 0 {
				limit = int32(n)
			}
			i++
		}
	}
	robinCli := robin.NewClient(cfg, authMgr, nil, nil)
	res, err := robinCli.ListConversationTurns(ctx, convID, limit, "")
	if err != nil {
		fatalf("failed to load conversation history: %v", err)
	}
	// If the server returns newest-first, reverse to display chronologically (oldest-first).
	turns := res.Turns
	if len(turns) > 1 && turns[0].TimestampUnix > turns[len(turns)-1].TimestampUnix {
		for l, r := 0, len(turns)-1; l < r; l, r = l+1, r-1 {
			turns[l], turns[r] = turns[r], turns[l]
		}
	}
	for i, t := range turns {
		fmt.Printf("--- Turn %d (req=%s, resp=%s, model=%s) ---\n", i+1, t.RequestID, t.ResponseID, t.ModelAttribution)
		fmt.Printf("You: %s\n\n", t.UserText)
		if t.Thoughts != "" {
			fmt.Printf("[Thoughts]\n%s\n\n", t.Thoughts)
		}
		fmt.Printf("Gemini: %s\n\n", t.ModelText)
	}
}

func handleAsk(ctx context.Context, cfg *config.Config, authMgr *auth.Manager, args []string) {
	var convID string
	var temp bool
	var showThoughts bool
	var promptParts []string
	for i := 0; i < len(args); i++ {
		switch args[i] {
		case "--conv", "-c":
			if i+1 < len(args) {
				convID = args[i+1]
				i++
			}
		case "--temp":
			temp = true
		case "--thoughts":
			showThoughts = true
		default:
			promptParts = append(promptParts, args[i])
		}
	}
	prompt := strings.TrimSpace(strings.Join(promptParts, " "))
	if prompt == "" {
		fatalf("usage: gemini-remote ask [--conv <id>] [--temp] [--thoughts] <prompt>")
	}

	robinCli := robin.NewClient(cfg, authMgr, nil, nil)
	params := proto.ChatQueryParams{
		Text:           prompt,
		ConversationID: convID,
		Temporary:      temp,
	}
	if convID != "" {
		if turns, err := robinCli.ListConversationTurns(ctx, convID, 1, ""); err == nil && len(turns.Turns) > 0 {
			last := turns.Turns[0]
			params.ParentRequestID = last.RequestID
			params.ParentResponseID = last.ResponseID
		}
	}

	printedThoughts := false
	printedAnswer := false
	final, err := robinCli.StreamQuery(ctx, params, func(ch proto.ChatStreamChunk) error {
		if showThoughts && ch.ThoughtsDelta != "" {
			if !printedThoughts {
				fmt.Fprint(os.Stderr, "[Thoughts] ")
				printedThoughts = true
			}
			fmt.Fprint(os.Stderr, ch.ThoughtsDelta)
		}
		if ch.Delta != "" {
			if printedThoughts && !printedAnswer {
				fmt.Fprintln(os.Stderr)
			}
			printedAnswer = true
			fmt.Print(ch.Delta)
		}
		return nil
	})
	if err != nil {
		fatalf("streaming query failed: %v", err)
	}
	fmt.Println()
	if final != nil && final.ConversationID != "" {
		fmt.Fprintf(os.Stderr, "(conversation_id=%s, model=%s)\n", final.ConversationID, final.ModelAttribution)
	}
}

func handleChatREPL(ctx context.Context, cfg *config.Config, authMgr *auth.Manager, args []string) {
	var convID string
	var temp bool
	for i := 0; i < len(args); i++ {
		switch args[i] {
		case "--conv", "-c":
			if i+1 < len(args) {
				convID = args[i+1]
				i++
			}
		case "--temp":
			temp = true
		}
	}

	robinCli := robin.NewClient(cfg, authMgr, nil, nil)
	var parentReqID, parentRespID string
	if convID != "" {
		if turns, err := robinCli.ListConversationTurns(ctx, convID, 1, ""); err == nil && len(turns.Turns) > 0 {
			parentReqID = turns.Turns[0].RequestID
			parentRespID = turns.Turns[0].ResponseID
			fmt.Printf("Continuing conversation: %s\n", convID)
		}
	}
	fmt.Println("Starting Gemini multi-turn chat. Type /exit or press Ctrl+D to quit.")

	sc := bufio.NewScanner(os.Stdin)
	sc.Buffer(make([]byte, 0, 64*1024), 1024*1024)
	for {
		fmt.Print("\nYou> ")
		if !sc.Scan() {
			fmt.Println()
			return
		}
		line := strings.TrimSpace(sc.Text())
		if line == "" {
			continue
		}
		if line == "/exit" || line == "/quit" {
			return
		}
		if line == "/new" {
			convID, parentReqID, parentRespID = "", "", ""
			fmt.Println("Starting a new conversation.")
			continue
		}

		fmt.Print("Gemini> ")
		final, err := robinCli.StreamQuery(ctx, proto.ChatQueryParams{
			Text:             line,
			ConversationID:   convID,
			ParentRequestID:  parentReqID,
			ParentResponseID: parentRespID,
			Temporary:        temp,
		}, func(ch proto.ChatStreamChunk) error {
			if ch.Delta != "" {
				fmt.Print(ch.Delta)
			}
			return nil
		})
		fmt.Println()
		if err != nil {
			fmt.Fprintf(os.Stderr, "error: %v\n", err)
			continue
		}
		if final != nil {
			if final.ConversationID != "" {
				convID = final.ConversationID
			}
			if final.RequestID != "" {
				parentReqID = final.RequestID
			}
			if final.ResponseID != "" {
				parentRespID = final.ResponseID
			}
		}
	}
}

func usageText() string {
	toolCount := len(tools.NewExecutor(nil, nil, nil, nil).Declarations())
	return fmt.Sprintf(`gemini-remote - Gemini remote control daemon and chat client for Linux (macOS Gemini.app compatible)

Commands:
  gemini-remote extract-keys <Gemini.app>   Extract OAuth credentials automatically from a macOS Gemini.app binary
  gemini-remote login [--no-browser]        Sign in with Google OAuth 2.0 PKCE
  gemini-remote import-token [<token>|-]    Register a Refresh/Access Token (reads stdin if omitted or '-')
  gemini-remote register                    Register this Linux machine and %d local tools with the Robin server
  gemini-remote unregister                  Unregister this device
  gemini-remote devices                     List remote desktop devices registered on the account
  gemini-remote serve                       Run the remote control and local IPC socket daemon
  gemini-remote chats [--limit N]           List recent Gemini conversations
  gemini-remote history <conv_id>           Show prompt/response history for a conversation
  gemini-remote branch <conv_id> [req_id] [resp_id]  Branch a new conversation from a turn (defaults to last turn)
  gemini-remote skills [--json] [--enable id|--disable id]  List server skills and toggle enable/disable state
  gemini-remote quota [--json]              Check live model/usage quota (GetUsageInfo + CheckGeminiQuota)
  gemini-remote imports [list|delete <id>] [--json]  List or delete external AI chat import history
  gemini-remote ask [--conv id] [--temp] [--thoughts] <prompt>   Send a single streaming prompt
  gemini-remote chat [--conv id] [--temp]   Start an interactive multi-turn streaming chat in the terminal
  gemini-remote folders [list|add|remove]   List, add, or remove allowed workspace folders
  gemini-remote service [install|uninstall|status]  Manage the systemd user service
  gemini-remote test-tool <name> [json]     Run a single local tool (%d total) for testing
  gemini-remote mcp-serve                   Run the stdio JSON-RPC 2.0 MCP delegation server
  gemini-remote mcp [show|set|models|usage] View or update MCP bridge defaults, models, and quota usage
  gemini-remote status                      Print current device ID, socket path, and config status
  gemini-remote doctor [--json]             Self-check auth, Robin, Punctual, and local socket protocols`, toolCount, toolCount)
}

func printUsage() {
	fmt.Println(usageText())
}

func fatalf(format string, args ...any) {
	fmt.Fprintf(os.Stderr, "error: "+format+"\n", args...)
	os.Exit(1)
}

func handleMCPServe(ctx context.Context, cfg *config.Config, authMgr *auth.Manager, args []string) {
	swarmHub := false
	httpAddr := ""
	profilesRaw := ""
	for i := 0; i < len(args); i++ {
		switch args[i] {
		case "--swarm-hub":
			swarmHub = true
		case "--http-addr":
			if i+1 < len(args) {
				i++
				httpAddr = strings.TrimSpace(args[i])
			}
		case "--profiles":
			if i+1 < len(args) {
				i++
				profilesRaw = strings.TrimSpace(args[i])
			}
		default:
			if strings.HasPrefix(args[i], "--http-addr=") {
				httpAddr = strings.TrimSpace(strings.TrimPrefix(args[i], "--http-addr="))
			} else if strings.HasPrefix(args[i], "--profiles=") {
				profilesRaw = strings.TrimSpace(strings.TrimPrefix(args[i], "--profiles="))
			}
		}
	}

	robinCli := robin.NewClient(cfg, authMgr, nil, nil)
	srv := mcp.NewBridgeServer(robinCli, config.LoadOrInit)
	defer srv.Close()
	srv.SetLiveStatusDir(mcp.DefaultLiveStatusDir())
	if swarmHub || httpAddr != "" {
		srv.SetSwarmHubMode(true)
	}
	if allowed := swarm.ParseProfileList(profilesRaw); len(allowed) > 0 {
		srv.SetSwarmAllowedProfiles(allowed)
	}
	if httpAddr != "" {
		fmt.Fprintf(os.Stderr, "[mcp] Swarm Hub HTTP MCP listening on %s (up to 15 agents/profile)\n", httpAddr)
		if err := srv.ServeHTTP(ctx, httpAddr); err != nil && ctx.Err() == nil {
			fatalf("MCP HTTP hub error: %v", err)
		}
		return
	}
	if err := srv.ServeStdio(ctx, os.Stdin, os.Stdout); err != nil && ctx.Err() == nil {
		fatalf("MCP server error: %v", err)
	}
}

func handleMCP(ctx context.Context, cfg *config.Config, authMgr *auth.Manager, args []string) {
	if len(args) == 0 {
		handleMCPShow(cfg, nil)
		return
	}
	switch args[0] {
	case "show", "status":
		handleMCPShow(cfg, args[1:])
	case "set":
		handleMCPSet(ctx, cfg, authMgr, args[1:])
	case "models":
		handleMCPModels(ctx, cfg, authMgr, args[1:])
	case "usage", "quota":
		handleMCPUsage(ctx, cfg, authMgr, args[1:])
	case "serve":
		handleMCPServe(ctx, cfg, authMgr, args[1:])
	case "help", "-h", "--help":
		printMCPUsage()
	default:
		printMCPUsage()
		fatalf("unknown mcp subcommand: %s", args[0])
	}
}

func printMCPUsage() {
	fmt.Println("gemini-remote mcp - MCP bridge configuration and inspection")
	fmt.Println("  gemini-remote mcp-serve [--swarm-hub] [--http-addr 127.0.0.1:8787]")
	fmt.Println("  gemini-remote mcp show [--json]")
	fmt.Println("  gemini-remote mcp set [--model <id|name|auto>] [--thinking <auto|low|medium|high>] [--device <id|local>] [--agent-task <true|false>] [--temporary <true|false>] [--reset]")
	fmt.Println("  gemini-remote mcp models [--json]")
	fmt.Println("  gemini-remote mcp usage [--json]   (alias: quota) show 5-hour/weekly usage and remaining quota")
}

func handleMCPShow(cfg *config.Config, args []string) {
	asJSON := false
	for _, a := range args {
		if a == "--json" {
			asJSON = true
		}
	}
	cfgPath, _ := config.ConfigPath()
	bridge := cfg.GetMCPBridge()

	effectiveModel := firstNonEmpty(bridge.DefaultModel, "auto (account default)")
	effectiveThinking := firstNonEmpty(bridge.DefaultThinkingLevel, "auto")
	effectiveDevice := firstNonEmpty(bridge.DefaultDeviceID, cfg.DeviceID)

	if asJSON {
		b, _ := json.MarshalIndent(map[string]any{
			"config_path":            cfgPath,
			"remote_enabled":         cfg.IsRemoteEnabled(),
			"default_model":          bridge.DefaultModel,
			"default_thinking_level": effectiveThinking,
			"default_device_id":      bridge.DefaultDeviceID,
			"effective_device_id":    effectiveDevice,
			"default_agent_task":     bridge.EffectiveAgentTask(),
			"default_temporary":      bridge.DefaultTemporary,
		}, "", "  ")
		fmt.Println(string(b))
		return
	}

	deviceLabel := effectiveDevice
	if bridge.DefaultDeviceID == "" {
		deviceLabel = fmt.Sprintf("%s (%s, local default)", cfg.DeviceName, cfg.DeviceID)
	}
	fmt.Printf("MCP bridge config (%s)\n", cfgPath)
	fmt.Printf("  Default model:  %s\n", effectiveModel)
	fmt.Printf("  Thinking level: %s\n", effectiveThinking)
	fmt.Printf("  Target device:  %s\n", deviceLabel)
	fmt.Printf("  Agent task:     %v\n", bridge.EffectiveAgentTask())
	fmt.Printf("  Temporary chat: %v\n", bridge.DefaultTemporary)
	fmt.Printf("  Remote enabled: %v\n", cfg.IsRemoteEnabled())
}
