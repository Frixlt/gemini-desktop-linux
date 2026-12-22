package main

import (
	"context"
	"encoding/json"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/auth"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/daemon"
	"github.com/sam/gemini-remote-linux/internal/mcp"
	"github.com/sam/gemini-remote-linux/internal/robin"
	"github.com/sam/gemini-remote-linux/internal/scotty"
	"github.com/sam/gemini-remote-linux/internal/tools"
	"io"
	"os"
	"os/signal"
	"path/filepath"
	"strings"
	"syscall"
)

func handleTestTool(ctx context.Context, cfg *config.Config, authMgr *auth.Manager, args []string) {
	if len(args) < 1 {
		fatalf("usage: gemini-remote test-tool <tool_name> ['{\"arg\":\"val\"}']")
	}
	toolName := args[0]
	toolArgs := make(map[string]any)
	if len(args) >= 2 {
		if err := json.Unmarshal([]byte(args[1]), &toolArgs); err != nil {
			fatalf("failed to parse JSON arguments: %v", err)
		}
	}
	mcpReg := mcp.NewRegistry(cfg)
	defer mcpReg.Close()
	exec := tools.NewExecutor(cfg, authMgr, scotty.NewUploader(), mcpReg)
	defer exec.Close()
	res := exec.ExecuteCall(ctx, tools.CallRequest{
		ID:   "local-test-1",
		Name: toolName,
		Args: toolArgs,
	}, false)
	enc, _ := json.MarshalIndent(res, "", "  ")
	fmt.Println(string(enc))
}

func stripProfileFlag(args []string) ([]string, string, error) {
	out := make([]string, 0, len(args))
	var profile string
	seenCmd := false
	for i := 0; i < len(args); i++ {
		arg := args[i]
		if arg == "--" {
			out = append(out, args[i:]...)
			break
		}
		if strings.HasPrefix(arg, "--profile=") {
			val := strings.TrimPrefix(arg, "--profile=")
			if strings.TrimSpace(val) == "" {
				return nil, "", fmt.Errorf("--profile option requires a profile name")
			}
			profile = val
			continue
		}
		if arg == "--profile" || arg == "-p" {
			if i+1 >= len(args) || strings.TrimSpace(args[i+1]) == "" {
				return nil, "", fmt.Errorf("--profile option requires a profile name")
			}
			profile = args[i+1]
			i++
			continue
		}
		if !strings.HasPrefix(arg, "-") {
			if seenCmd {
				out = append(out, args[i:]...)
				break
			}
			seenCmd = true
		}
		out = append(out, arg)
	}
	return out, profile, nil
}

func main() {
	restArgs, profileArg, perr := stripProfileFlag(os.Args[1:])
	if perr != nil {
		fatalf("%v", perr)
	}
	if profileArg != "" {
		if err := config.SetProfile(profileArg); err != nil {
			fatalf("invalid profile name: %v", err)
		}
	}
	os.Args = append([]string{os.Args[0]}, restArgs...)

	if len(os.Args) < 2 {
		printUsage()
		os.Exit(1)
	}

	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()

	if os.Args[1] == "profiles" {
		profs, err := config.ListProfiles()
		if err != nil {
			fatalf("failed to list profiles: %v", err)
		}
		for _, p := range profs {
			_ = config.SetProfile(p)
			tokPath, _ := config.TokenPath()
			sockPath, _ := config.SocketPath()
			_, hasTok := os.Stat(tokPath)
			_, hasSock := os.Stat(sockPath)
			fmt.Printf("%-12s logged_in=%-5v socket_present=%-5v (%s)\n", p, hasTok == nil, hasSock == nil, sockPath)
		}
		return
	}

	cfg, err := config.LoadOrInit()
	if err != nil {
		fatalf("failed to load config: %v", err)
	}
	authMgr := auth.NewManager()
	_ = authMgr.LoadFromDisk()

	cmd := os.Args[1]
	switch cmd {
	case "extract-keys":
		if len(os.Args) < 3 {
			fatalf("usage: gemini-remote extract-keys <Gemini.app or Gemini binary path>")
		}
		cid, csec, err := auth.ExtractCredentialsFromApp(os.Args[2])
		if err != nil {
			fatalf("failed to extract OAuth credentials: %v", err)
		}
		cfg.OAuthClientID = cid
		cfg.OAuthClientSecret = csec
		if err := cfg.Save(); err != nil {
			fatalf("failed to save config file: %v", err)
		}
		cfgPath, _ := config.ConfigPath()
		fmt.Printf("OAuth credentials extracted and saved (%s)\n", cfgPath)

	case "login":
		noBrowser := len(os.Args) > 2 && os.Args[2] == "--no-browser"
		if err := authMgr.LoginInteractive(ctx, !noBrowser); err != nil {
			fatalf("OAuth login failed: %v", err)
		}
		fmt.Println("OAuth login and token save completed.")

	case "import-token":
		raw, err := readImportToken(os.Args[2:], os.Stdin)
		if err != nil {
			fatalf("usage: gemini-remote import-token [<token>|-] (reads stdin if omitted or '-')\n%v", err)
		}
		if err := authMgr.ImportToken(ctx, raw); err != nil {
			fatalf("failed to import token: %v", err)
		}
		fmt.Println("Token saved and refresh verified.")

	case "register":
		// RegisterDevice only needs tool declaration schemas; external MCP probing/startup is unnecessary.
		exec := tools.NewExecutor(cfg, authMgr, nil, nil)
		robinCli := robin.NewClient(cfg, authMgr, exec, nil)
		res, err := robinCli.RegisterDevice(ctx)
		if err != nil {
			fatalf("RegisterDevice failed: %v", err)
		}
		fmt.Printf("Device registered:\n  device_id:        %s\n  device_name:      %s\n  target_surface:   %d (GEMINI_MACOS)\n  delivery_address: %s\n",
			cfg.DeviceID, cfg.DeviceName, res.TargetSurface, res.DeliveryAddress)

	case "unregister":
		targetID := cfg.DeviceID
		subArgs := os.Args[2:]
		for i := 0; i < len(subArgs); i++ {
			if subArgs[i] == "--device-id" && i+1 < len(subArgs) {
				targetID = strings.TrimSpace(subArgs[i+1])
				i++
			} else if strings.HasPrefix(subArgs[i], "--device-id=") {
				targetID = strings.TrimSpace(strings.TrimPrefix(subArgs[i], "--device-id="))
			}
		}
		robinCli := robin.NewClient(cfg, authMgr, nil, nil)
		if err := robinCli.UnregisterDeviceByID(ctx, targetID); err != nil {
			fatalf("UnregisterDevice failed: %v", err)
		}
		fmt.Printf("Device unregistered (device_id=%s)\n", targetID)

	case "devices":
		robinCli := robin.NewClient(cfg, authMgr, nil, nil)
		devs, err := robinCli.ListDevices(ctx)
		if err != nil {
			fatalf("ListDevices failed: %v", err)
		}
		if len(devs) == 0 {
			fmt.Println("No remote desktop devices are registered.")
			return
		}
		for i, dev := range devs {
			fmt.Printf("[%d] %s (device_id=%s, remote=%v, tools=%d)\n",
				i+1, dev.DeviceName, dev.DeviceID, dev.RemoteEnabled, dev.ToolCount)
			for _, f := range dev.Folders {
				fmt.Printf("    - folder: %s\n", f)
			}
		}

	case "serve":
		d := daemon.New(cfg, authMgr)
		defer d.Close()
		if err := d.Serve(ctx); err != nil && ctx.Err() == nil {
			d.Close()
			fatalf("daemon exited abnormally: %v", err)
		}

	case "agent":
		robinCli := robin.NewClient(cfg, authMgr, nil, nil)
		jsonOut := len(os.Args) > 2 && os.Args[2] == "--json"
		mono, monoErr := robinCli.GetMonothreadConversation(ctx, "", 10, "", true)
		runs, runsErr := robinCli.ListVegaTaskRuns(ctx, "", 15, "", false)
		tasks, tasksErr := robinCli.ListVegaTasks(ctx, false, 15, "")
		if jsonOut {
			enc := json.NewEncoder(os.Stdout)
			enc.SetIndent("", "  ")
			errStr := func(e error) string {
				if e == nil {
					return ""
				}
				return e.Error()
			}
			_ = enc.Encode(map[string]any{
				"monothread": mono,
				"runs":       runs,
				"tasks":      tasks,
				"errors": map[string]string{
					"monothread": errStr(monoErr),
					"runs":       errStr(runsErr),
					"tasks":      errStr(tasksErr),
				},
			})
			return
		}
		if monoErr != nil {
			fmt.Printf("Monothread lookup failed: %v\n", monoErr)
		} else if mono != nil {
			fmt.Printf("Monothread: conversation_id=%s turns=%d clusters=%d in_flight=%s\n",
				mono.ConversationID, len(mono.Turns), len(mono.TopicClusters), mono.InFlightRequestID)
		}
		if runsErr != nil {
			fmt.Printf("VegaTaskRuns lookup failed: %v\n", runsErr)
		} else if runs != nil {
			fmt.Printf("Agent Runs: %d\n", len(runs.Runs))
			for i, r := range runs.Runs {
				fmt.Printf("  [%d] [%s] %s (run_id=%s, task_id=%s)\n", i+1, r.StateLabel, r.Title, r.RunID, r.TaskID)
			}
		}
		if tasksErr != nil {
			fmt.Printf("VegaTasks lookup failed: %v\n", tasksErr)
		} else if tasks != nil {
			fmt.Printf("Agent Tasks: %d\n", len(tasks.Tasks))
			for i, t := range tasks.Tasks {
				fmt.Printf("  [%d] [%s] %s (task_id=%s)\n", i+1, t.StatusLabel, t.Title, t.TaskID)
			}
		}

	case "folders":
		handleFolders(cfg, os.Args[2:])

	case "service":
		handleService(os.Args[2:])

	case "test-tool":
		handleTestTool(ctx, cfg, authMgr, os.Args[2:])

	case "chats":
		handleChats(ctx, cfg, authMgr, os.Args[2:])

	case "history":
		handleHistory(ctx, cfg, authMgr, os.Args[2:])

	case "branch":
		handleBranch(ctx, cfg, authMgr, os.Args[2:])

	case "skills":
		handleSkills(ctx, cfg, authMgr, os.Args[2:])

	case "quota":
		handleQuota(ctx, cfg, authMgr, os.Args[2:])

	case "imports":
		handleImports(ctx, cfg, authMgr, os.Args[2:])

	case "ask":
		handleAsk(ctx, cfg, authMgr, os.Args[2:])

	case "chat":
		handleChatREPL(ctx, cfg, authMgr, os.Args[2:])

	case "mcp-serve":
		handleMCPServe(ctx, cfg, authMgr, os.Args[2:])

	case "mcp":
		handleMCP(ctx, cfg, authMgr, os.Args[2:])

	case "status":
		cfgPath, _ := config.ConfigPath()
		tokPath, _ := config.TokenPath()
		sockPath, _ := config.SocketPath()
		fmt.Printf("Config file:       %s\nToken file:        %s\nLocal socket:      %s\nDevice ID:         %s\nDevice name:       %s\nConnected folders: %v\n",
			cfgPath, tokPath, sockPath, cfg.DeviceID, cfg.DeviceName, cfg.ConnectedFolders)

	case "doctor":
		handleDoctor(ctx, cfg, authMgr, os.Args[2:])

	default:
		printUsage()
		os.Exit(1)
	}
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

func readImportToken(args []string, stdin io.Reader) (string, error) {
	if len(args) > 0 && args[0] != "-" {
		tok := strings.TrimSpace(args[0])
		if tok == "" {
			return "", fmt.Errorf("token is empty")
		}
		return tok, nil
	}
	if stdin == nil {
		return "", fmt.Errorf("cannot read token from stdin")
	}
	data, err := io.ReadAll(io.LimitReader(stdin, 64*1024))
	if err != nil {
		return "", fmt.Errorf("failed reading token from stdin: %w", err)
	}
	tok := strings.TrimSpace(string(data))
	if tok == "" {
		return "", fmt.Errorf("no valid token received from stdin")
	}
	return tok, nil
}

func addConnectedFolder(cfg *config.Config, rawPath string) (string, bool, error) {
	expanded := expandHomePath(strings.TrimSpace(rawPath))
	if expanded == "" {
		return "", false, fmt.Errorf("path is empty")
	}
	abs, err := filepath.Abs(expanded)
	if err != nil {
		return "", false, fmt.Errorf("invalid path: %w", err)
	}
	st, err := os.Stat(abs)
	if err != nil {
		return "", false, fmt.Errorf("cannot access path: %w", err)
	}
	if !st.IsDir() {
		return "", false, fmt.Errorf("not a directory: %s", abs)
	}
	for _, existing := range cfg.ConnectedFolders {
		if existing == abs {
			return abs, false, nil
		}
	}
	cfg.ConnectedFolders = append(cfg.ConnectedFolders, abs)
	return abs, true, nil
}

func removeConnectedFolder(cfg *config.Config, rawPath string) (string, bool) {
	expanded := expandHomePath(strings.TrimSpace(rawPath))
	abs, _ := filepath.Abs(expanded)
	var next []string
	removed := false
	for _, existing := range cfg.ConnectedFolders {
		if existing == abs || existing == rawPath || existing == expanded {
			removed = true
			continue
		}
		next = append(next, existing)
	}
	if removed {
		cfg.ConnectedFolders = next
	}
	return abs, removed
}

func handleFolders(cfg *config.Config, args []string) {
	if len(args) == 0 || args[0] == "list" {
		for _, f := range cfg.ConnectedFolders {
			fmt.Println(f)
		}
		return
	}
	switch args[0] {
	case "add":
		if len(args) < 2 {
			fatalf("usage: gemini-remote folders add <path>")
		}
		abs, added, err := addConnectedFolder(cfg, args[1])
		if err != nil {
			fatalf("%v", err)
		}
		if !added {
			fmt.Println("Folder is already registered:", abs)
			return
		}
		if err := cfg.Save(); err != nil {
			fatalf("failed to save config: %v", err)
		}
		fmt.Println("Added connected folder:", abs)
	case "remove":
		if len(args) < 2 {
			fatalf("usage: gemini-remote folders remove <path>")
		}
		abs, removed := removeConnectedFolder(cfg, args[1])
		if !removed {
			fmt.Println("Folder is not registered:", abs)
			return
		}
		if err := cfg.Save(); err != nil {
			fatalf("failed to save config: %v", err)
		}
		fmt.Println("Removed connected folder:", abs)
	default:
		fatalf("unknown folders subcommand: %s", args[0])
	}
}
