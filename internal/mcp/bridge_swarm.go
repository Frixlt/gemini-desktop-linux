package mcp

import (
	"context"
	"encoding/json"
	"fmt"
	"os"
	"strings"
	"time"

	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/swarm"
)

// SetSwarmStore overrides the swarm store (mainly for tests).
func (s *BridgeServer) SetSwarmStore(store *swarm.Store) {
	s.swarmStore = store
}

// SetSwarmHubMode enables external/cross-account hub mode (all 15 slots per profile available for workers).
func (s *BridgeServer) SetSwarmHubMode(enabled bool) {
	s.swarmHubMode = enabled
}

// SetSwarmAllowedProfiles restricts cross-account swarm routing and discovery to a specific set of profiles (e.g. default, 3, 4).
func (s *BridgeServer) SetSwarmAllowedProfiles(profiles []string) {
	s.swarmAllowedProfiles = profiles
}

func (s *BridgeServer) getSwarmStore() *swarm.Store {
	if s.swarmStore != nil {
		return s.swarmStore
	}
	return swarm.NewStore("")
}

func activeLocalProfileName() string {
	p := strings.TrimSpace(config.ActiveProfile())
	if p == "" {
		return "default"
	}
	return p
}

func withSwarmPromptContext(prompt, swarmID, agentName string, channels []string) string {
	if swarmID == "" || agentName == "" {
		return prompt
	}
	chList := "main"
	if len(channels) > 0 {
		chList = strings.Join(channels, ", ")
	}
	return prompt + fmt.Sprintf(
		"\n\n[Swarm Context] You are member @%s in swarm_id=%q (channels: %s). "+
			"Coordinate directly with peers via local-subagent MCP tools: "+
			"swarm_read(swarm_id=%q, agent_name=%q, since=0, status=true), "+
			"swarm_post(swarm_id=%q, agent_name=%q, text=\"@peer update\", wake=true), "+
			"swarm_wait(swarm_id=%q, agent_name=%q, since=0, mentions_only=true).",
		agentName, swarmID, chList, swarmID, agentName, swarmID, agentName, swarmID, agentName,
	)
}

func swarmToolDefs() []bridgeToolDef {
	return []bridgeToolDef{
		{
			Name:        "swarm_post",
			Description: "Post a message to a shared cross-agent and cross-account Swarm board. Mention peers with @agent_name to notify them; set wake=true to wake idle mentioned agents automatically.",
			InputSchema: map[string]any{
				"type": "object",
				"properties": map[string]any{
					"swarm_id":   map[string]any{"type": "string", "description": "Swarm identifier."},
					"agent_name": map[string]any{"type": "string", "description": "Your agent name on the board."},
					"channel":    map[string]any{"type": "string", "description": "Optional channel name (default: 'main')."},
					"text":       map[string]any{"type": "string", "description": "Message body. Use @name to mention peers."},
					"wake":       map[string]any{"type": "boolean", "description": "If true, automatically wake idle mentioned agents via their conversation or profile daemon."},
				},
				"required": []string{"swarm_id", "agent_name", "text"},
			},
		},
		{
			Name:        "swarm_read",
			Description: "Read messages from a Swarm board after a sequence number (#seq) and/or inspect the live member roster, channels, and per-profile slot usage.",
			InputSchema: map[string]any{
				"type": "object",
				"properties": map[string]any{
					"swarm_id":   map[string]any{"type": "string", "description": "Swarm identifier."},
					"agent_name": map[string]any{"type": "string", "description": "Optional reader agent name."},
					"since":      map[string]any{"type": "integer", "minimum": 0, "description": "Return messages with seq > since (default 0)."},
					"channel":    map[string]any{"type": "string", "description": "Optional channel filter ('*' for all channels)."},
					"limit":      map[string]any{"type": "integer", "minimum": 0, "description": "Maximum messages to return (0 or omitted = unlimited)."},
					"status":     map[string]any{"type": "boolean", "description": "If true, include live member roster table and per-profile parallel slot counts."},
				},
				"required": []string{"swarm_id"},
			},
		},
		{
			Name:        "swarm_wait",
			Description: "Park this agent on the Swarm board until a new mention or message arrives, the swarm stops, or timeout expires.",
			InputSchema: map[string]any{
				"type": "object",
				"properties": map[string]any{
					"swarm_id":      map[string]any{"type": "string", "description": "Swarm identifier."},
					"agent_name":    map[string]any{"type": "string", "description": "Your agent name."},
					"since":         map[string]any{"type": "integer", "minimum": 0, "description": "Wait for messages with seq > since."},
					"mentions_only": map[string]any{"type": "boolean", "description": "If true (default), wake only on direct mentions."},
					"wait_seconds":  map[string]any{"type": "integer", "minimum": 1, "maximum": 120, "description": "Maximum seconds to park waiting (default 30, max 120)."},
				},
				"required": []string{"swarm_id", "agent_name"},
			},
		},
		{
			Name:        "swarm_plan_set",
			Description: "Update the Swarm plan (goal, per-agent tasks, and outcome threads) displayed in the Rust Swarm right-hand panel.",
			InputSchema: map[string]any{
				"type": "object",
				"properties": map[string]any{
					"swarm_id":            map[string]any{"type": "string", "description": "Swarm identifier."},
					"goal_title":          map[string]any{"type": "string", "description": "Short swarm goal title."},
					"goal_line":           map[string]any{"type": "string", "description": "Current status line."},
					"tasks":               map[string]any{"type": "object", "description": "Map of agent_name to short task description."},
					"threads":             map[string]any{"type": "array", "description": "Outcome threads list."},
					"max_messages":        map[string]any{"type": "integer", "minimum": 0, "description": "Optional message limit (0 = unlimited, board has no hard cap)."},
					"max_wakes_per_agent": map[string]any{"type": "integer", "minimum": 1, "maximum": 50},
				},
				"required": []string{"swarm_id", "goal_title"},
			},
		},
		{
			Name:        "swarm_stop",
			Description: "Stop an active Swarm immediately and mark all working/waiting agents as stopped.",
			InputSchema: map[string]any{
				"type": "object",
				"properties": map[string]any{
					"swarm_id": map[string]any{"type": "string", "description": "Swarm identifier."},
					"author":   map[string]any{"type": "string", "description": "Who stopped the swarm."},
					"reason":   map[string]any{"type": "string", "description": "Short reason for stopping."},
				},
				"required": []string{"swarm_id"},
			},
		},
		{
			Name:        "swarm_list",
			Description: "List active and recent Swarms plus live parallel agent slot capacity across all configured local Gemini profiles (up to 15 per account).",
			InputSchema: map[string]any{
				"type":       "object",
				"properties": map[string]any{},
			},
		},
	}
}

func (s *BridgeServer) handleSwarmPost(rawArgs json.RawMessage) bridgeToolCallResult {
	var args struct {
		SwarmID   string `json:"swarm_id"`
		AgentName string `json:"agent_name"`
		Channel   string `json:"channel"`
		Text      string `json:"text"`
		Wake      bool   `json:"wake"`
	}
	if err := json.Unmarshal(rawArgs, &args); err != nil {
		return bridgeErrorResult(fmt.Errorf("failed to parse swarm_post arguments: %w", err))
	}
	store := s.getSwarmStore()
	msg, mentions, err := store.Post(args.SwarmID, args.AgentName, activeLocalProfileName(), args.Channel, args.Text)
	if err != nil {
		return bridgeErrorResult(err)
	}

	var woken []string
	var wakeErrors []string
	if args.Wake && len(mentions) > 0 {
		woken, wakeErrors = s.wakeMentionedAgents(args.SwarmID, msg, mentions)
	}

	payload := map[string]any{
		"ok":       true,
		"message":  msg,
		"mentions": mentions,
	}
	if len(woken) > 0 {
		payload["woken_agents"] = woken
	}
	if len(wakeErrors) > 0 {
		payload["wake_errors"] = wakeErrors
	}
	b, _ := json.MarshalIndent(payload, "", "  ")
	return bridgeTextResult(string(b))
}

func (s *BridgeServer) wakeMentionedAgents(swarmID string, msg *swarm.BoardMessage, mentions []string) ([]string, []string) {
	store := s.getSwarmStore()
	members, _, _, err := store.Status(swarmID)
	if err != nil {
		return nil, []string{err.Error()}
	}
	byName := make(map[string]swarm.Member, len(members))
	for _, m := range members {
		byName[m.Name] = m
	}

	var targets []swarm.Member
	for _, mn := range mentions {
		if mn == msg.Author {
			continue
		}
		if mn == "all" {
			for _, m := range members {
				if m.Name != msg.Author && m.State != "working" && m.ConversationID != "" {
					targets = append(targets, m)
				}
			}
			continue
		}
		if m, ok := byName[mn]; ok && m.State != "working" && m.ConversationID != "" {
			targets = append(targets, m)
		}
	}

	var woken []string
	var wakeErrs []string
	localProf := activeLocalProfileName()
	for _, target := range targets {
		updated, werr := store.IncrementWake(swarmID, target.Name)
		if werr != nil {
			wakeErrs = append(wakeErrs, werr.Error())
			continue
		}
		wakePrompt := fmt.Sprintf(
			"[Swarm #%d from @%s in #%s]\n%s\n\nReply on the board via swarm_post(swarm_id=%q, agent_name=%q).",
			msg.Seq, msg.Author, msg.Channel, msg.Text, swarmID, target.Name,
		)
		sock, serr := config.SocketPathForProfile(target.Profile)
		if target.Profile != localProf && serr == nil && sock != "" {
			_ = store.UpdateMemberState(swarmID, target.Name, "working", target.ConversationID)
			go func(t swarm.Member, sockPath, prompt string) {
				ctx, cancel := context.WithTimeout(context.Background(), 10*time.Minute)
				defer cancel()
				res, rerr := swarm.RemoteStreamChat(ctx, sockPath, swarm.RemoteChatRequest{
					Text:           prompt,
					ConversationID: t.ConversationID,
					AgentTask:      true,
				})
				if rerr != nil {
					_ = store.UpdateMemberState(swarmID, t.Name, "failed", t.ConversationID)
					return
				}
				convID := t.ConversationID
				if res != nil && res.ConversationID != "" {
					convID = res.ConversationID
				}
				_ = store.UpdateMemberState(swarmID, t.Name, "waiting", convID)
			}(updated, sock, wakePrompt)
			woken = append(woken, fmt.Sprintf("%s/%s", target.Name, target.Profile))
			continue
		}
		_ = store.UpdateMemberState(swarmID, target.Name, "working", target.ConversationID)
		go func(t swarm.Member, prompt string) {
			ctx, cancel := context.WithTimeout(context.Background(), 10*time.Minute)
			defer cancel()
			argsJSON, _ := json.Marshal(bridgeRunArgs{
				Prompt:         prompt,
				ConversationID: t.ConversationID,
				SwarmID:        swarmID,
				AgentName:      t.Name,
				Profile:        t.Profile,
			})
			_ = s.handleRun(ctx, argsJSON, nil, "", nil)
		}(updated, wakePrompt)
		woken = append(woken, fmt.Sprintf("%s/%s", target.Name, target.Profile))
	}
	return woken, wakeErrs
}

func (s *BridgeServer) handleSwarmRead(rawArgs json.RawMessage) bridgeToolCallResult {
	var args struct {
		SwarmID   string `json:"swarm_id"`
		AgentName string `json:"agent_name"`
		Since     int64  `json:"since"`
		Channel   string `json:"channel"`
		Limit     int    `json:"limit"`
		Status    bool   `json:"status"`
	}
	if err := json.Unmarshal(rawArgs, &args); err != nil {
		return bridgeErrorResult(fmt.Errorf("failed to parse swarm_read arguments: %w", err))
	}
	store := s.getSwarmStore()
	msgs, head, err := store.Read(args.SwarmID, args.AgentName, args.Since, args.Channel, args.Limit)
	if err != nil {
		return bridgeErrorResult(err)
	}
	payload := map[string]any{
		"swarm_id": swarm.SanitizeID(args.SwarmID),
		"head_seq": head,
		"messages": msgs,
	}
	if args.Status {
		members, _, plan, serr := store.Status(args.SwarmID)
		if serr == nil {
			payload["members"] = members
			payload["plan"] = plan
			payload["profiles"] = swarm.DiscoverProfilesAllowed(store, s.swarmHubMode, s.swarmAllowedProfiles)
		}
	}
	b, _ := json.MarshalIndent(payload, "", "  ")
	return bridgeTextResult(string(b))
}

func (s *BridgeServer) handleSwarmWait(ctx context.Context, rawArgs json.RawMessage) bridgeToolCallResult {
	var args struct {
		SwarmID      string `json:"swarm_id"`
		AgentName    string `json:"agent_name"`
		Since        int64  `json:"since"`
		MentionsOnly *bool  `json:"mentions_only"`
		WaitSeconds  int    `json:"wait_seconds"`
	}
	if err := json.Unmarshal(rawArgs, &args); err != nil {
		return bridgeErrorResult(fmt.Errorf("failed to parse swarm_wait arguments: %w", err))
	}
	mentionsOnly := true
	if args.MentionsOnly != nil {
		mentionsOnly = *args.MentionsOnly
	}
	timeout := 30 * time.Second
	if args.WaitSeconds > 0 {
		timeout = time.Duration(args.WaitSeconds) * time.Second
	}
	store := s.getSwarmStore()
	msgs, head, stopped, err := store.Wait(ctx, args.SwarmID, args.AgentName, args.Since, mentionsOnly, timeout)
	if err != nil {
		return bridgeErrorResult(err)
	}
	payload := map[string]any{
		"swarm_id": swarm.SanitizeID(args.SwarmID),
		"head_seq": head,
		"stopped":  stopped,
		"woken":    len(msgs) > 0,
		"messages": msgs,
	}
	b, _ := json.MarshalIndent(payload, "", "  ")
	return bridgeTextResult(string(b))
}

func (s *BridgeServer) handleSwarmPlanSet(rawArgs json.RawMessage) bridgeToolCallResult {
	var args struct {
		SwarmID          string             `json:"swarm_id"`
		GoalTitle        string             `json:"goal_title"`
		GoalLine         string             `json:"goal_line"`
		Tasks            map[string]string  `json:"tasks"`
		Threads          []swarm.PlanThread `json:"threads"`
		MaxMessages      int                `json:"max_messages"`
		MaxWakesPerAgent int                `json:"max_wakes_per_agent"`
	}
	if err := json.Unmarshal(rawArgs, &args); err != nil {
		return bridgeErrorResult(fmt.Errorf("failed to parse swarm_plan_set arguments: %w", err))
	}
	store := s.getSwarmStore()
	plan := swarm.Plan{
		Goal:             swarm.PlanGoal{Title: strings.TrimSpace(args.GoalTitle), Line: strings.TrimSpace(args.GoalLine)},
		Tasks:            args.Tasks,
		Threads:          args.Threads,
		MaxMessages:      args.MaxMessages,
		MaxWakesPerAgent: args.MaxWakesPerAgent,
	}
	if err := store.SetPlan(args.SwarmID, plan); err != nil {
		return bridgeErrorResult(err)
	}
	b, _ := json.MarshalIndent(map[string]any{"ok": true, "swarm_id": swarm.SanitizeID(args.SwarmID), "plan": plan}, "", "  ")
	return bridgeTextResult(string(b))
}

func (s *BridgeServer) handleSwarmStop(rawArgs json.RawMessage) bridgeToolCallResult {
	var args struct {
		SwarmID string `json:"swarm_id"`
		Author  string `json:"author"`
		Reason  string `json:"reason"`
	}
	if err := json.Unmarshal(rawArgs, &args); err != nil {
		return bridgeErrorResult(fmt.Errorf("failed to parse swarm_stop arguments: %w", err))
	}
	store := s.getSwarmStore()
	if err := store.Stop(args.SwarmID, args.Author, args.Reason); err != nil {
		return bridgeErrorResult(err)
	}
	b, _ := json.MarshalIndent(map[string]any{"ok": true, "swarm_id": swarm.SanitizeID(args.SwarmID), "stopped": true}, "", "  ")
	return bridgeTextResult(string(b))
}

func (s *BridgeServer) handleSwarmList() bridgeToolCallResult {
	store := s.getSwarmStore()
	swarms, err := store.ListSwarms()
	if err != nil {
		return bridgeErrorResult(err)
	}
	profiles := swarm.DiscoverProfilesAllowed(store, s.swarmHubMode, s.swarmAllowedProfiles)
	totalActive, totalCap := 0, 0
	for _, p := range profiles {
		if p.Online {
			totalActive += p.ActiveSlots
			totalCap += p.Limit
		}
	}
	payload := map[string]any{
		"swarms":               swarms,
		"profiles":             profiles,
		"total_active_slots":   totalActive,
		"total_capacity_slots": totalCap,
		"max_per_profile":      swarm.MaxParallelPerProfile,
	}
	b, _ := json.MarshalIndent(payload, "", "  ")
	return bridgeTextResult(string(b))
}

// startCrossProfileJob executes a swarm worker on another local account daemon via its Unix socket.
func (s *BridgeServer) startCrossProfileJob(ep swarm.ProfileEndpoint, args bridgeRunArgs, promptText string, agentTask bool, temporary bool, thinkingVal int32) *bridgeJob {
	jobCtx, cancel := context.WithCancel(context.Background())
	now := time.Now()
	id := fmt.Sprintf("xjob_%s_%d_%d", ep.Profile, os.Getpid(), s.jobSeq.Add(1))
	job := &bridgeJob{
		id:             id,
		startedAt:      now,
		lastActivityAt: now,
		status:         bridgeJobRunning,
		phase:          "cross_profile:" + ep.Profile,
		agentTask:      agentTask,
		conversationID: strings.TrimSpace(args.ConversationID),
		targetDevice:   "profile:" + ep.Profile,
		seenTools:      make(map[string]int),
		done:           make(chan struct{}),
		cancel:         cancel,
	}
	s.jobsMu.Lock()
	if s.jobs == nil {
		s.jobs = make(map[string]*bridgeJob)
	}
	s.jobs[id] = job
	s.jobOrder = append(s.jobOrder, id)
	s.jobsMu.Unlock()

	store := s.getSwarmStore()
	swarmID := swarm.SanitizeID(args.SwarmID)
	agentName := strings.ToLower(swarm.SanitizeID(args.AgentName))
	if swarmID != "" && agentName != "" {
		_ = store.UpsertMember(swarmID, swarm.Member{
			Name:           agentName,
			Role:           args.Role,
			Profile:        ep.Profile,
			JobID:          id,
			ConversationID: strings.TrimSpace(args.ConversationID),
			Channels:       args.Channels,
			State:          "working",
		})
	}

	go func() {
		defer cancel()
		defer close(job.done)
		res, err := swarm.RemoteStreamChat(jobCtx, ep.SocketPath, swarm.RemoteChatRequest{
			Text:           promptText,
			ConversationID: strings.TrimSpace(args.ConversationID),
			Temporary:      temporary,
			AgentTask:      agentTask,
			ThinkingLevel:  thinkingVal,
			FilePaths:      args.FilePaths,
		})
		job.mu.Lock()
		job.finishedAt = time.Now()
		job.lastActivityAt = job.finishedAt
		if err != nil {
			if jobCtx.Err() != nil {
				job.status = bridgeJobCancelled
				job.phase = "cancelled"
			} else {
				job.status = bridgeJobFailed
				job.phase = "failed"
				job.errText = err.Error()
				job.finalResult = bridgeErrorResult(err)
			}
		} else {
			job.status = bridgeJobCompleted
			job.phase = "completed"
			body := ""
			if res != nil {
				body = res.Text
				job.setStreamedTextLocked(res.Text)
				if res.ConversationID != "" {
					job.conversationID = res.ConversationID
				}
			}
			job.finalResult = formatRunResult(body, job.conversationID, "", "profile:"+ep.Profile, agentTask, nil)
		}
		finalConv := job.conversationID
		finalState := "waiting"
		if job.status == bridgeJobFailed {
			finalState = "failed"
		} else if job.status == bridgeJobCancelled {
			finalState = "stopped"
		}
		job.mu.Unlock()
		if swarmID != "" && agentName != "" {
			_ = store.UpdateMemberState(swarmID, agentName, finalState, finalConv)
		}
	}()
	return job
}
