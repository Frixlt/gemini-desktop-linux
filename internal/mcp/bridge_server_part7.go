package mcp

import (
	"context"
	"encoding/json"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"github.com/sam/gemini-remote-linux/internal/swarm"
	"os"
	"path/filepath"
	"strings"
	"sync"
)

func formatRunResult(body, convID, modelAttr, targetDev string, agentTask bool, activities []proto.RemoteToolActivity) bridgeToolCallResult {
	var out strings.Builder
	out.WriteString(strings.TrimSpace(body))
	if out.Len() == 0 {
		out.WriteString("(empty response)")
	}

	if blocked := collectPolicyBlockedActivities(activities); len(blocked) > 0 {
		out.WriteString("\n\n⚠ Server policy block detected (did not reach PC): ")
		out.WriteString(strings.Join(blocked, ", "))
		out.WriteString("\nCause/Resolution: ")
		out.WriteString(policyBlockedNotice)
	}

	var meta []string
	if convID != "" {
		meta = append(meta, "conversation_id="+convID)
	}
	if modelAttr != "" {
		meta = append(meta, "model="+modelAttr)
	}
	if targetDev != "" && agentTask {
		meta = append(meta, "device="+targetDev)
	}
	if len(activities) > 0 {
		names := make([]string, 0, len(activities))
		for _, a := range activities {
			if formatted := formatActivity(a); formatted != "" {
				names = append(names, formatted)
			}
		}
		if len(names) > 0 {
			meta = append(meta, "tools="+strings.Join(names, ", "))
		}
	}
	if len(meta) > 0 {
		out.WriteString("\n\n[")
		out.WriteString(strings.Join(meta, " | "))
		out.WriteString("]")
	}
	return bridgeTextResult(out.String())
}

func (s *BridgeServer) handleWait(ctx context.Context, rawArgs json.RawMessage, progressToken json.RawMessage, notify func(method string, params any)) bridgeToolCallResult {
	var args bridgeWaitArgs
	if len(rawArgs) > 0 {
		if err := json.Unmarshal(rawArgs, &args); err != nil {
			return bridgeErrorResult(fmt.Errorf("failed to parse arguments: %w", err))
		}
	}
	jobID := strings.TrimSpace(args.JobID)
	if jobID == "" {
		return bridgeErrorResult(fmt.Errorf("job_id argument is empty"))
	}

	s.jobsMu.Lock()
	job := s.jobs[jobID]
	s.jobsMu.Unlock()
	if job == nil {
		return bridgeErrorResult(fmt.Errorf("job not found: %s", jobID))
	}
	return s.waitForJob(ctx, job, s.resolveWaitPolicy(args.WaitSeconds), progressToken, notify)
}

func (s *BridgeServer) handleCancel(rawArgs json.RawMessage) bridgeToolCallResult {
	var args bridgeCancelArgs
	if len(rawArgs) > 0 {
		if err := json.Unmarshal(rawArgs, &args); err != nil {
			return bridgeErrorResult(fmt.Errorf("failed to parse arguments: %w", err))
		}
	}
	jobID := strings.TrimSpace(args.JobID)
	if jobID == "" {
		return bridgeErrorResult(fmt.Errorf("job_id argument is empty"))
	}

	s.jobsMu.Lock()
	job := s.jobs[jobID]
	s.jobsMu.Unlock()
	if job == nil {
		return bridgeErrorResult(fmt.Errorf("job not found: %s", jobID))
	}

	job.mu.Lock()
	prev := job.status
	clientConvID := job.clientConvID
	if job.status == bridgeJobRunning && job.cancel != nil {
		job.status = bridgeJobCancelled
		job.cancel()
	}
	cur := job.status
	job.mu.Unlock()
	s.syncLiveStatusAfterDone(clientConvID)

	b, _ := json.MarshalIndent(map[string]any{
		"job_id":          jobID,
		"previous_status": string(prev),
		"status":          string(cur),
	}, "", "  ")
	return bridgeTextResult(string(b))
}

func (s *BridgeServer) handleRun(ctx context.Context, rawArgs json.RawMessage, progressToken json.RawMessage, clientConvID string, notify func(method string, params any)) bridgeToolCallResult {
	var args bridgeRunArgs
	if len(rawArgs) > 0 {
		if err := json.Unmarshal(rawArgs, &args); err != nil {
			return bridgeErrorResult(fmt.Errorf("failed to parse arguments: %w", err))
		}
	}
	if strings.TrimSpace(args.Prompt) == "" {
		return bridgeErrorResult(fmt.Errorf("prompt argument is empty"))
	}

	cfg, err := s.loadConfig()
	if err != nil {
		return bridgeErrorResult(fmt.Errorf("failed to load config: %w", err))
	}
	if mode := strings.ToLower(strings.TrimSpace(args.ComputerUse)); mode != "" {
		fast, err := s.pickComputerUse(ctx, mode, args)
		if err != nil {
			return bridgeErrorResult(err)
		}
		args.Prompt = withComputerUseMention(args.Prompt)
		if fast {
			job := s.startJob(proto.ChatQueryParams{Text: args.Prompt, FastComputerUse: true}, false, cfg.DeviceName, clientConvID)
			return s.waitForJob(ctx, job, s.resolveRunWaitPolicy(args.WaitSeconds), progressToken, notify)
		}
		// The screen belongs to this PC, so route here even if another device is default.
		here := true
		args.AgentTask, args.DeviceID = &here, cfg.DeviceID
	}
	bridge := cfg.GetMCPBridge()

	agentTask := bridge.EffectiveAgentTask()
	if args.AgentTask != nil {
		agentTask = *args.AgentTask
	}
	temporary := bridge.DefaultTemporary
	if args.Temporary != nil {
		temporary = *args.Temporary
	}

	deviceID := strings.TrimSpace(args.DeviceID)
	if deviceID == "" {
		deviceID = strings.TrimSpace(bridge.DefaultDeviceID)
	}
	if deviceID == "" && agentTask {
		deviceID = strings.TrimSpace(cfg.DeviceID)
	}
	deviceName := ""
	if strings.EqualFold(deviceID, cfg.DeviceID) {
		deviceName = cfg.DeviceName
	}

	modelQuery := strings.TrimSpace(args.Model)
	if modelQuery == "" {
		modelQuery = strings.TrimSpace(bridge.DefaultModel)
	}
	if strings.EqualFold(modelQuery, "auto") {
		modelQuery = ""
	}

	thinkingRaw := strings.TrimSpace(args.ThinkingLevel)
	if thinkingRaw == "" {
		thinkingRaw = strings.TrimSpace(bridge.DefaultThinkingLevel)
	}
	_, thinkingVal, err := config.NormalizeThinkingLevel(thinkingRaw)
	if err != nil {
		return bridgeErrorResult(err)
	}

	promptText := args.Prompt
	// The caller project path is only meaningful when remote tools run on this PC (local daemon).
	if agentTask && strings.EqualFold(deviceID, cfg.DeviceID) {
		wd, werr := s.resolveWorkingDir(cfg, args.WorkingDir)
		if werr != nil {
			return bridgeErrorResult(werr)
		}
		promptText = withWorkingDirContext(promptText, wd)
	}

	swarmID := swarm.SanitizeID(args.SwarmID)
	agentName := strings.ToLower(swarm.SanitizeID(args.AgentName))
	if swarmID != "" && agentName != "" {
		promptText = withSwarmPromptContext(promptText, swarmID, agentName, args.Channels)
	}

	// Enforce per-profile 15-agent parallel cap and optional cross-account routing.
	externalOrch := args.ExternalOrchestrator || s.swarmHubMode
	reqProfile := strings.TrimSpace(args.Profile)
	localProf := activeLocalProfileName()
	if swarmID != "" || reqProfile != "" || len(s.swarmAllowedProfiles) > 0 {
		store := s.getSwarmStore()
		useRouter := strings.EqualFold(reqProfile, "auto") ||
			strings.Contains(reqProfile, ",") ||
			(reqProfile != "" && !strings.EqualFold(swarm.NormalizeProfileName(reqProfile), localProf)) ||
			(reqProfile == "" && len(s.swarmAllowedProfiles) > 0)
		if useRouter {
			ep, perr := swarm.SelectBestProfileFrom(store, reqProfile, externalOrch, s.swarmAllowedProfiles)
			if perr != nil {
				return bridgeErrorResult(perr)
			}
			if !strings.EqualFold(ep.Profile, localProf) {
				job := s.startCrossProfileJob(ep, args, promptText, agentTask, temporary, thinkingVal)
				return s.waitForJob(ctx, job, s.resolveRunWaitPolicy(args.WaitSeconds), progressToken, notify)
			}
		} else if swarmID != "" {
			if _, _, cerr := store.CheckProfileCapacity(localProf, !externalOrch); cerr != nil {
				return bridgeErrorResult(cerr)
			}
		}
	}

	queryParams := proto.ChatQueryParams{
		Text:           promptText,
		ConversationID: strings.TrimSpace(args.ConversationID),
		Temporary:      temporary,
		AgentTask:      agentTask,
		FilePaths:      args.FilePaths,
	}
	if agentTask {
		queryParams.TargetDeviceID = deviceID
		queryParams.TargetDeviceName = deviceName
	}

	// Model resolution, parent turn lookup, target device metadata, and local daemon warm-up are independent, so run them in parallel.
	wantLocalSession := agentTask &&
		strings.EqualFold(deviceID, cfg.DeviceID) &&
		cfg.IsRemoteEnabled() &&
		os.Getenv("GEMINI_DISABLE_LOCAL_SESSION") != "1"
	var (
		preWG             sync.WaitGroup
		statusRes         *proto.UserStatusResult
		statusErr         error
		turnsRes          *proto.ListConversationTurnsResult
		devsRes           []proto.RegisteredDeviceSummary
		localSessionReady bool
	)
	if modelQuery != "" {
		preWG.Add(1)
		go func() {
			defer preWG.Done()
			statusRes, statusErr = s.backend.GetUserStatus(ctx)
		}()
	}
	if queryParams.ConversationID != "" {
		preWG.Add(1)
		go func() {
			defer preWG.Done()
			if turns, terr := s.backend.ListConversationTurns(ctx, queryParams.ConversationID, 1, ""); terr == nil {
				turnsRes = turns
			}
		}()
	}
	if agentTask && deviceID != "" {
		preWG.Add(1)
		go func() {
			defer preWG.Done()
			if devs, derr := s.backend.ListDevices(ctx); derr == nil {
				devsRes = devs
			}
		}()
	}
	if wantLocalSession {
		preWG.Add(1)
		go func() {
			defer preWG.Done()
			if queryParams.ConversationID != "" {
				localSessionReady = s.ensureDaemonSession(ctx, queryParams.ConversationID)
			} else {
				localSessionReady = s.checkDaemonLocalReady(ctx)
			}
		}()
	}
	preWG.Wait()

	supportsThinking := true
	if modelQuery != "" {
		if statusErr != nil {
			return bridgeErrorResult(fmt.Errorf("failed to fetch model list: %w", statusErr))
		}
		if statusRes != nil {
			if matched, ok := ResolveModel(statusRes.Models, modelQuery); ok {
				queryParams.ModeCategory = matched.ModeCategory
				queryParams.ModeVariantID = matched.ID
				supportsThinking = matched.SupportsThinking
			} else {
				return bridgeErrorResult(fmt.Errorf("model not found: %q (use gemini_remote_models to list available models)", modelQuery))
			}
		} else {
			return bridgeErrorResult(fmt.Errorf("model not found: %q (use gemini_remote_models to list available models)", modelQuery))
		}
	}
	if supportsThinking && thinkingVal != 0 {
		queryParams.ThinkingLevel = thinkingVal
	}

	if turnsRes != nil && len(turnsRes.Turns) > 0 {
		queryParams.ParentRequestID = turnsRes.Turns[0].RequestID
		queryParams.ParentResponseID = turnsRes.Turns[0].ResponseID
	}
	if agentTask && deviceID != "" && len(devsRes) > 0 {
		for _, dev := range devsRes {
			if strings.EqualFold(dev.DeviceID, deviceID) {
				if queryParams.TargetDeviceName == "" {
					queryParams.TargetDeviceName = dev.DeviceName
				}
				if deviceName == "" {
					deviceName = dev.DeviceName
				}
				if !localSessionReady {
					queryParams.TargetDeliveryToken = dev.DeliveryToken
				}
				queryParams.TargetDesktopInfoRaw = dev.RawDesktopInfo
				break
			}
		}
	}
	if localSessionReady {
		queryParams.TargetIsLocalSession = true
		queryParams.TargetDeliveryToken = ""
	}

	job := s.startJob(queryParams, agentTask, deviceName, clientConvID)
	if swarmID != "" && agentName != "" {
		store := s.getSwarmStore()
		_ = store.UpsertMember(swarmID, swarm.Member{
			Name:           agentName,
			Role:           args.Role,
			Profile:        localProf,
			JobID:          job.id,
			ConversationID: queryParams.ConversationID,
			Channels:       args.Channels,
			State:          "working",
		})
		go func(j *bridgeJob, sid, aname string) {
			<-j.done
			j.mu.Lock()
			st := j.status
			cid := j.conversationID
			j.mu.Unlock()
			nextState := "waiting"
			switch st {
			case bridgeJobFailed:
				nextState = "failed"
			case bridgeJobCancelled:
				nextState = "stopped"
			}
			_ = store.UpdateMemberState(sid, aname, nextState, cid)
		}(job, swarmID, agentName)
	}
	return s.waitForJob(ctx, job, s.resolveRunWaitPolicy(args.WaitSeconds), progressToken, notify)
}

// resolveWorkingDir determines the caller's project path: errors if an explicit argument is outside connected folders,
// and when omitted, uses the bridge process cwd or silently omits it (returns "") if outside connected folders.
func (s *BridgeServer) resolveWorkingDir(cfg *config.Config, explicit string) (string, error) {
	folders := cfg.CloneConnectedFolders()
	within := func(p string) (string, bool) {
		abs, err := filepath.Abs(expandHomePath(p))
		if err != nil {
			return "", false
		}
		for _, f := range folders {
			if strings.TrimSpace(f) != "" && isWithinRoot(expandHomePath(f), abs) {
				return abs, true
			}
		}
		return "", false
	}

	if p := strings.TrimSpace(explicit); p != "" {
		if strings.IndexByte(p, 0) != -1 {
			return "", fmt.Errorf("invalid working_directory")
		}
		abs, ok := within(p)
		if !ok {
			return "", fmt.Errorf("working_directory is outside connected folders: %s (connect it with gemini-remote folders add)", p)
		}
		if st, err := os.Stat(abs); err != nil || !st.IsDir() {
			return "", fmt.Errorf("working_directory is not an existing directory: %s", abs)
		}
		return abs, nil
	}
	if s.getwd == nil {
		return "", nil
	}
	wd, err := s.getwd()
	if err != nil || strings.TrimSpace(wd) == "" {
		return "", nil
	}
	abs, ok := within(wd)
	if !ok {
		return "", nil
	}
	// Omit the connected folder root itself (e.g. ~/dev/git-repo) since it does not identify a specific project.
	for _, f := range folders {
		if fa, err := filepath.Abs(expandHomePath(f)); err == nil && filepath.Clean(fa) == filepath.Clean(abs) {
			return "", nil
		}
	}
	return abs, nil
}

// withWorkingDirContext appends workspace directory context at the end of the prompt
// so upstream auto-title generation sees the actual task prompt instead of boilerplate.
func withWorkingDirContext(prompt, wd string) string {
	if wd == "" {
		return prompt
	}
	return prompt + "\n\n[Workspace context] The user's current project directory is " + wd + ". " +
		"Treat it as the working directory: pass it as working_directory for command tools and resolve relative file paths against it."
}

func (s *BridgeServer) handleModels(ctx context.Context) bridgeToolCallResult {
	cfg, _ := s.loadConfig()
	var bridge config.MCPBridgeConfig
	if cfg != nil {
		bridge = cfg.GetMCPBridge()
	}

	status, err := s.backend.GetUserStatus(ctx)
	if err != nil {
		return bridgeErrorResult(err)
	}

	payload := map[string]any{
		"tier":                   status.Tier,
		"default_model":          bridge.DefaultModel,
		"default_thinking_level": bridge.DefaultThinkingLevel,
		"models":                 status.Models,
	}
	b, _ := json.MarshalIndent(payload, "", "  ")
	return bridgeTextResult(string(b))
}

func (s *BridgeServer) handleStatus() bridgeToolCallResult {
	cfg, err := s.loadConfig()
	if err != nil {
		return bridgeErrorResult(err)
	}
	bridge := cfg.GetMCPBridge()
	payload := map[string]any{
		"device_id":         cfg.DeviceID,
		"device_name":       cfg.DeviceName,
		"remote_enabled":    cfg.IsRemoteEnabled(),
		"connected_folders": cfg.CloneConnectedFolders(),
		"mcp_bridge": map[string]any{
			"default_model":          bridge.DefaultModel,
			"default_thinking_level": bridge.DefaultThinkingLevel,
			"default_device_id":      bridge.DefaultDeviceID,
			"default_agent_task":     bridge.EffectiveAgentTask(),
			"default_temporary":      bridge.DefaultTemporary,
		},
	}
	b, _ := json.MarshalIndent(payload, "", "  ")
	return bridgeTextResult(string(b))
}

func (s *BridgeServer) handleDevices(ctx context.Context) bridgeToolCallResult {
	devs, err := s.backend.ListDevices(ctx)
	if err != nil {
		return bridgeErrorResult(err)
	}
	b, _ := json.MarshalIndent(map[string]any{"devices": devs}, "", "  ")
	return bridgeTextResult(string(b))
}

// UsageBucketSummary holds the computed summary for a single quota bucket (5-hour session or weekly limit).
type UsageBucketSummary struct {
	BucketType       int32   `json:"bucket_type"`
	Window           string  `json:"window"`
	Label            string  `json:"label"`
	UsedPercent      float64 `json:"used_percent"`
	RemainingPercent float64 `json:"remaining_percent"`
	RemainingVal     int64   `json:"remaining_val,omitempty"`
	MaxVal           int64   `json:"max_val,omitempty"`
	ResetAtUnix      int64   `json:"reset_at_unix,omitempty"`
	ResetAt          string  `json:"reset_at,omitempty"`
	ResetIn          string  `json:"reset_in,omitempty"`
}

// UsageSummary holds the overall account quota usage summary.
type UsageSummary struct {
	Buckets    []UsageBucketSummary `json:"buckets"`
	NoticeText string               `json:"notice_text,omitempty"`
	SupportURL string               `json:"support_url,omitempty"`
}
