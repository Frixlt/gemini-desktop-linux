package main

import (
	"context"
	"encoding/json"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/auth"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/mcp"
	"github.com/sam/gemini-remote-linux/internal/robin"
	"os"
	"strconv"
	"strings"
	"time"
)

func applyMCPSetArgs(cfg *config.Config, args []string) (bool, string, error) {
	if len(args) == 0 {
		return false, "", fmt.Errorf("specify at least one option to change")
	}
	bridge := cfg.GetMCPBridge()
	changed := false
	setModel := ""

	for i := 0; i < len(args); i++ {
		arg := args[i]
		val := ""
		hasEq := false
		if eq := strings.IndexByte(arg, '='); eq > 0 {
			val = arg[eq+1:]
			arg = arg[:eq]
			hasEq = true
		}
		needVal := func(name string) (string, error) {
			if hasEq {
				return val, nil
			}
			if i+1 >= len(args) {
				return "", fmt.Errorf("%s requires a value", name)
			}
			i++
			return args[i], nil
		}

		switch arg {
		case "--reset":
			bridge = config.MCPBridgeConfig{}
			setModel = ""
			changed = true
		case "--model", "-m":
			v, err := needVal(arg)
			if err != nil {
				return false, "", err
			}
			v = strings.TrimSpace(v)
			if v == "" || strings.EqualFold(v, "auto") || strings.EqualFold(v, "none") {
				bridge.DefaultModel = ""
				setModel = ""
			} else {
				bridge.DefaultModel = v
				setModel = v
			}
			changed = true
		case "--thinking", "-t":
			v, err := needVal(arg)
			if err != nil {
				return false, "", err
			}
			canon, _, err := config.NormalizeThinkingLevel(v)
			if err != nil {
				return false, "", err
			}
			if canon == "auto" {
				bridge.DefaultThinkingLevel = ""
			} else {
				bridge.DefaultThinkingLevel = canon
			}
			changed = true
		case "--device", "-d":
			v, err := needVal(arg)
			if err != nil {
				return false, "", err
			}
			v = strings.TrimSpace(v)
			if v == "" || strings.EqualFold(v, "local") || strings.EqualFold(v, "auto") {
				bridge.DefaultDeviceID = ""
			} else {
				bridge.DefaultDeviceID = v
			}
			changed = true
		case "--agent-task":
			v, err := needVal(arg)
			if err != nil {
				return false, "", err
			}
			b, err := strconv.ParseBool(strings.TrimSpace(v))
			if err != nil {
				return false, "", fmt.Errorf("--agent-task must be true or false: %q", v)
			}
			bridge.DefaultAgentTask = &b
			changed = true
		case "--temporary":
			v, err := needVal(arg)
			if err != nil {
				return false, "", err
			}
			b, err := strconv.ParseBool(strings.TrimSpace(v))
			if err != nil {
				return false, "", fmt.Errorf("--temporary must be true or false: %q", v)
			}
			bridge.DefaultTemporary = b
			changed = true
		default:
			return false, "", fmt.Errorf("unknown option: %s", arg)
		}
	}

	cfg.SetMCPBridge(bridge)
	return changed, setModel, nil
}

func handleMCPSet(ctx context.Context, cfg *config.Config, authMgr *auth.Manager, args []string) {
	changed, setModel, err := applyMCPSetArgs(cfg, args)
	if err != nil {
		fatalf("%v", err)
	}
	if !changed {
		return
	}
	if setModel != "" {
		robinCli := robin.NewClient(cfg, authMgr, nil, nil)
		if st, merr := robinCli.GetUserStatus(ctx); merr == nil && st != nil && len(st.Models) > 0 {
			if matched, ok := mcp.ResolveModel(st.Models, setModel); ok {
				b := cfg.GetMCPBridge()
				b.DefaultModel = matched.ID
				cfg.SetMCPBridge(b)
				fmt.Printf("Model confirmed: %s (%s)\n", matched.ID, firstNonEmpty(matched.TitleForPicker, matched.Title))
			} else {
				fmt.Fprintf(os.Stderr, "warning: %q was not found in the account model list; saving value as entered.\n", setModel)
			}
		}
	}
	if err := cfg.Save(); err != nil {
		fatalf("failed to save config: %v", err)
	}
	fmt.Println("Saved MCP bridge config.")
	handleMCPShow(cfg, nil)
}

func handleMCPModels(ctx context.Context, cfg *config.Config, authMgr *auth.Manager, args []string) {
	asJSON := false
	for _, a := range args {
		if a == "--json" {
			asJSON = true
		}
	}
	robinCli := robin.NewClient(cfg, authMgr, nil, nil)
	status, err := robinCli.GetUserStatus(ctx)
	if err != nil {
		fatalf("failed to list models: %v", err)
	}
	bridge := cfg.GetMCPBridge()
	if asJSON {
		b, _ := json.MarshalIndent(map[string]any{
			"tier":          status.Tier,
			"default_model": bridge.DefaultModel,
			"models":        status.Models,
		}, "", "  ")
		fmt.Println(string(b))
		return
	}
	fmt.Printf("Available Gemini models (tier: %s)\n", firstNonEmpty(status.Tier, "unknown"))
	for _, m := range status.Models {
		mark := " "
		if bridge.DefaultModel != "" && strings.EqualFold(bridge.DefaultModel, m.ID) {
			mark = "*"
		}
		title := firstNonEmpty(m.TitleForPicker, m.Title, m.ModeName)
		thinking := "no"
		if m.SupportsThinking {
			thinking = "yes"
		}
		fmt.Printf(" %s %-28s  cat=%-2d  thinking=%-3s  %s\n", mark, m.ID, m.ModeCategory, thinking, title)
	}
}

func handleMCPUsage(ctx context.Context, cfg *config.Config, authMgr *auth.Manager, args []string) {
	asJSON := false
	for _, a := range args {
		if a == "--json" {
			asJSON = true
		}
	}
	robinCli := robin.NewClient(cfg, authMgr, nil, nil)
	info, err := robinCli.GetUsageInfo(ctx)
	if err != nil {
		fatalf("failed to fetch usage limits: %v", err)
	}
	sum := mcp.SummarizeUsage(info, time.Now())
	if asJSON {
		b, _ := json.MarshalIndent(sum, "", "  ")
		fmt.Println(string(b))
		return
	}
	fmt.Println(mcp.FormatUsageText(sum))
}

func firstNonEmpty(vals ...string) string {
	for _, v := range vals {
		if strings.TrimSpace(v) != "" {
			return v
		}
	}
	return ""
}

func handleBranch(ctx context.Context, cfg *config.Config, authMgr *auth.Manager, args []string) {
	if len(args) < 1 || strings.TrimSpace(args[0]) == "" {
		fatalf("usage: gemini-remote branch <conversation_id> [request_id] [response_id]")
	}
	convID := strings.TrimSpace(args[0])
	reqID := ""
	respID := ""
	if len(args) >= 2 {
		reqID = strings.TrimSpace(args[1])
	}
	if len(args) >= 3 {
		respID = strings.TrimSpace(args[2])
	}
	robinCli := robin.NewClient(cfg, authMgr, nil, nil)
	if reqID == "" || respID == "" {
		turns, err := robinCli.ListConversationTurns(ctx, convID, 1, "")
		if err != nil {
			fatalf("failed to fetch conversation turns: %v", err)
		}
		if len(turns.Turns) == 0 {
			fatalf("conversation %s has no turns to branch from", convID)
		}
		if reqID == "" {
			reqID = turns.Turns[0].RequestID
		}
		if respID == "" {
			respID = turns.Turns[0].ResponseID
		}
	}
	branched, err := robinCli.BranchConversation(ctx, convID, reqID, respID)
	if err != nil {
		fatalf("failed to branch conversation: %v", err)
	}
	fmt.Printf("Conversation branched:\n  conversation_id: %s\n  title:           %s\n",
		branched.ConversationID, firstNonEmpty(branched.Title, "(untitled)"))
}

func handleSkills(ctx context.Context, cfg *config.Config, authMgr *auth.Manager, args []string) {
	asJSON := false
	includeContent := false
	enableID := ""
	disableID := ""
	for i := 0; i < len(args); i++ {
		switch args[i] {
		case "--json":
			asJSON = true
		case "--include-content":
			includeContent = true
		case "--enable":
			if i+1 >= len(args) {
				fatalf("--enable requires a skill_id")
			}
			i++
			enableID = strings.TrimSpace(args[i])
		case "--disable":
			if i+1 >= len(args) {
				fatalf("--disable requires a skill_id")
			}
			i++
			disableID = strings.TrimSpace(args[i])
		default:
			fatalf("unknown option: %s", args[i])
		}
	}
	robinCli := robin.NewClient(cfg, authMgr, nil, nil)
	if enableID != "" || disableID != "" {
		id := enableID
		enabled := true
		if disableID != "" {
			id = disableID
			enabled = false
		}
		updated, err := robinCli.SetSkillEnabled(ctx, id, enabled)
		if err != nil {
			fatalf("failed to update skill state: %v", err)
		}
		if asJSON {
			b, _ := json.MarshalIndent(updated, "", "  ")
			fmt.Println(string(b))
			return
		}
		fmt.Printf("Skill state updated: %s (%s) enabled=%v\n",
			firstNonEmpty(updated.DisplayName, updated.SkillID), updated.SkillID, updated.Enabled)
		return
	}
	res, err := robinCli.ListSkills(ctx, includeContent, 50, "")
	if err != nil {
		fatalf("failed to list skills: %v", err)
	}
	if asJSON {
		b, _ := json.MarshalIndent(res, "", "  ")
		fmt.Println(string(b))
		return
	}
	if len(res.Skills) == 0 {
		fmt.Println("No skills registered on the server.")
		return
	}
	for i, sk := range res.Skills {
		state := "off"
		if sk.Enabled {
			state = "on "
		}
		fmt.Printf("[%2d] [%s] %-24s  %s\n", i+1, state, sk.SkillID, firstNonEmpty(sk.DisplayName, "(unnamed)"))
		if sk.Description != "" {
			fmt.Printf("     %s\n", sk.Description)
		}
	}
}

func handleQuota(ctx context.Context, cfg *config.Config, authMgr *auth.Manager, args []string) {
	asJSON := false
	for _, a := range args {
		if a == "--json" {
			asJSON = true
		}
	}
	robinCli := robin.NewClient(cfg, authMgr, nil, nil)
	usageInfo, usageErr := robinCli.GetUsageInfo(ctx)
	quotaRes, quotaErr := robinCli.CheckGeminiQuota(ctx, nil)
	if usageErr != nil && quotaErr != nil {
		fatalf("failed to fetch quota (GetUsageInfo: %v / CheckGeminiQuota: %v)", usageErr, quotaErr)
	}
	if asJSON {
		out := map[string]any{}
		if usageInfo != nil {
			out["usage"] = mcp.SummarizeUsage(usageInfo, time.Now())
		}
		if quotaRes != nil {
			out["gemini_quota"] = quotaRes
		}
		b, _ := json.MarshalIndent(out, "", "  ")
		fmt.Println(string(b))
		return
	}
	if usageInfo != nil {
		fmt.Println(mcp.FormatUsageText(mcp.SummarizeUsage(usageInfo, time.Now())))
	}
	if quotaRes != nil {
		if quotaRes.BestBardModeForNextTurn != "" {
			fmt.Printf("\nRecommended mode for next turn: %s\n", quotaRes.BestBardModeForNextTurn)
		}
		for i, q := range quotaRes.Quotas {
			fmt.Printf("  [Quota %d] mode=%d action=%d remaining=%d%% (%.1f/%.1f)",
				i+1, q.Context.Mode, q.Context.Action, q.Percentage, q.AvailableQuota, q.MaxQuota)
			if q.NextRefillAtUnix > 0 {
				fmt.Printf(" refill=%s", time.Unix(q.NextRefillAtUnix, 0).Local().Format("2006-01-02 15:04"))
			}
			fmt.Println()
			if q.BannerText != "" {
				fmt.Printf("    Note: %s\n", q.BannerText)
			}
		}
	}
}

func handleImports(ctx context.Context, cfg *config.Config, authMgr *auth.Manager, args []string) {
	sub := "list"
	asJSON := false
	targetID := ""
	if len(args) > 0 && !strings.HasPrefix(args[0], "-") {
		sub = args[0]
		args = args[1:]
	}
	for _, a := range args {
		if a == "--json" {
			asJSON = true
		} else if targetID == "" {
			targetID = strings.TrimSpace(a)
		}
	}
	robinCli := robin.NewClient(cfg, authMgr, nil, nil)
	switch sub {
	case "list":
		entries, err := robinCli.ListImports(ctx)
		if err != nil {
			fatalf("failed to list imports: %v", err)
		}
		if asJSON {
			b, _ := json.MarshalIndent(map[string]any{"entries": entries}, "", "  ")
			fmt.Println(string(b))
			return
		}
		if len(entries) == 0 {
			fmt.Println("No external AI chat imports found.")
			return
		}
		for i, e := range entries {
			ts := "-"
			if e.ImportTimestampUnix > 0 {
				ts = time.Unix(e.ImportTimestampUnix, 0).Local().Format("2006-01-02 15:04")
			}
			fmt.Printf("[%2d] %-24s  status=%-11s  chats=%d  at=%s\n",
				i+1, e.ID, e.StatusLabel, e.ConversationCount, ts)
		}
	case "delete":
		if targetID == "" {
			fatalf("usage: gemini-remote imports delete <import_id>")
		}
		if err := robinCli.DeleteImport(ctx, targetID); err != nil {
			fatalf("failed to delete import record: %v", err)
		}
		fmt.Printf("Deleted import record: %s\n", targetID)
	default:
		fatalf("usage: gemini-remote imports [list|delete <import_id>] [--json]")
	}
}
