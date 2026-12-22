package localapi

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"github.com/sam/gemini-remote-linux/internal/robin"
	"github.com/sam/gemini-remote-linux/internal/tools"
	"net"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"
)

func (s *Server) handleChatStream(w http.ResponseWriter, r *http.Request) {
	var params proto.ChatQueryParams
	if err := decodeJSONBody(w, r, &params); err != nil {
		writeDecodeError(w, err)
		return
	}
	if strings.TrimSpace(params.Text) == "" && len(params.FilePaths) == 0 && len(params.Attachments) == 0 {
		writeError(w, http.StatusBadRequest, fmt.Errorf("text or attachment is required"))
		return
	}
	if params.FastComputerUse {
		s.streamFastComputerUse(w, r, params)
		return
	}
	if !s.requireRobinClient(w) {
		return
	}

	writeSSE, ok := startSSE(w)
	if !ok {
		return
	}

	// Treat Monothread (agent_direct_message) requests as agent mode,
	// and default any agent task (including cross-profile swarm workers) to the local PC
	// when remote control is enabled and no explicit target device is specified.
	if params.AgentDirectMessage {
		params.AgentTask = true
	}
	if params.AgentTask &&
		strings.TrimSpace(params.TargetDeviceID) == "" &&
		s.cfg.IsRemoteEnabled() &&
		strings.TrimSpace(s.cfg.DeviceID) != "" {
		params.TargetDeviceID = s.cfg.DeviceID
		if strings.TrimSpace(params.TargetDeviceName) == "" {
			params.TargetDeviceName = s.cfg.DeviceName
		}
	}

	// For agent tasks targeting this PC, switch to local session mode (TargetIsLocalSession=true)
	// and proactively connect the daemon's ExecuteRemoteTools stream instead of using Punctual wakeups.
	proactiveLocal := false
	proactiveStarted := false
	if params.AgentTask && s.remoteCtrl != nil && s.cfg.IsRemoteEnabled() &&
		os.Getenv("GEMINI_DISABLE_LOCAL_SESSION") != "1" &&
		strings.EqualFold(strings.TrimSpace(params.TargetDeviceID), strings.TrimSpace(s.cfg.DeviceID)) {
		if cid := strings.TrimSpace(params.ConversationID); cid != "" {
			if s.remoteCtrl.EnsureProactiveSession(cid) {
				params.TargetIsLocalSession = true
				params.TargetDeliveryToken = ""
				proactiveLocal = true
				proactiveStarted = true
			}
		} else {
			params.TargetIsLocalSession = true
			params.TargetDeliveryToken = ""
			proactiveLocal = true
		}
	}

	var prevSentText, prevSentThoughts string
	final, err := s.robinCli.StreamQuery(r.Context(), params, func(chunk proto.ChatStreamChunk) error {
		if proactiveLocal && !proactiveStarted && strings.TrimSpace(chunk.ConversationID) != "" {
			proactiveStarted = true
			s.remoteCtrl.EnsureProactiveSession(chunk.ConversationID)
		}
		if s.remoteCtrl != nil && len(chunk.ToolActivities) > 0 {
			targetConvID := strings.TrimSpace(chunk.ConversationID)
			if targetConvID == "" {
				targetConvID = strings.TrimSpace(params.ConversationID)
			}
			if targetConvID != "" {
				s.remoteCtrl.AnnotateToolActivities(targetConvID, chunk.ToolActivities)
				// Do not stamp PolicyBlocked during live SSE chunks before the remote-control channel has recorded call_id.
				for i := range chunk.ToolActivities {
					chunk.ToolActivities[i].PolicyBlocked = false
				}
			}
		}
		wire := compactStreamChunk(chunk, &prevSentText, &prevSentThoughts)
		return writeSSE("chunk", wire)
	})
	if err != nil {
		convID := strings.TrimSpace(params.ConversationID)
		reqID := ""
		if final != nil {
			if c := strings.TrimSpace(final.ConversationID); c != "" {
				convID = c
			}
			reqID = strings.TrimSpace(final.RequestID)
		}
		if !params.Temporary && convID != "" && r.Context().Err() == nil && robin.IsStreamEOFError(err) {
			if recovered, ok := s.recoverChatTurnAfterEOF(r.Context(), convID, reqID, params.ParentRequestID, final); ok {
				fmt.Printf("[localapi] recovered chat/stream response via turn refetch after premature EOF (conv=%s, req=%s)\n", convID, recovered.RequestID)
				final = recovered
				err = nil
			}
		}
	}
	if err != nil {
		convIDForLog := strings.TrimSpace(params.ConversationID)
		if final != nil && strings.TrimSpace(final.ConversationID) != "" {
			convIDForLog = strings.TrimSpace(final.ConversationID)
		}
		fmt.Printf("[localapi] chat/stream failed (conv=%s, attachments=%d, err=%v)\n", convIDForLog, len(params.FilePaths)+len(params.Attachments), err)
		if werr := writeSSE("error", map[string]string{"error": err.Error()}); werr != nil {
			fmt.Printf("[localapi] failed to send chat/stream error SSE event (conv=%s, err=%v)\n", convIDForLog, werr)
		}
		return
	}
	// Selectively invalidate media/library caches only when the new response includes media, artifacts, tools, or attachments.
	hasMediaOrArtifact := len(params.FilePaths) > 0 ||
		len(params.Attachments) > 0 ||
		len(final.Artifacts) > 0 ||
		len(final.ToolActivities) > 0 ||
		strings.Contains(final.Text, "googleusercontent.com/image_generation_content/") ||
		strings.Contains(final.Text, "immersive_entry_chip/")
	if hasMediaOrArtifact {
		s.invalidateMediaCache()
		s.libraryCache.Invalidate()
	}
	if !params.Temporary && len(params.FilePaths) > 0 {
		entries := make([]LibraryEntry, 0, len(params.FilePaths))
		for _, fp := range params.FilePaths {
			ext := strings.ToLower(filepath.Ext(fp))
			kind := "file"
			switch ext {
			case ".png", ".jpg", ".jpeg", ".webp", ".gif":
				kind = "image"
			case ".wav", ".mp3", ".m4a", ".ogg", ".flac":
				kind = "audio"
			}
			entries = append(entries, LibraryEntry{
				Kind:           kind,
				Title:          filepath.Base(fp),
				Path:           fp,
				Preview:        params.Text,
				ConversationID: final.ConversationID,
			})
		}
		s.store.AddLibraryEntries(entries)
	}
	if s.remoteCtrl != nil && len(final.ToolActivities) > 0 {
		targetConvID := strings.TrimSpace(final.ConversationID)
		if targetConvID == "" {
			targetConvID = strings.TrimSpace(params.ConversationID)
		}
		if targetConvID != "" {
			s.remoteCtrl.AnnotateToolActivities(targetConvID, final.ToolActivities)
		}
		// Keep pending calls on partial/in-flight turns from being falsely flagged as policy-blocked.
		if final.CompletenessState == proto.CompletenessPartial {
			for i := range final.ToolActivities {
				final.ToolActivities[i].PolicyBlocked = false
			}
		}
	}
	if werr := writeSSE("done", final); werr != nil {
		fmt.Printf("[localapi] failed to send chat/stream done SSE event (conv=%s, err=%v)\n", final.ConversationID, werr)
	}
}

// compactStreamChunk omits resending cumulative full Text/Thoughts during pure prefix-growth segments,
// reducing SSE serialization and transport cost from O(N^2) to O(N). Full text is kept on non-prefix replacements.
func compactStreamChunk(chunk proto.ChatStreamChunk, prevText, prevThoughts *string) proto.ChatStreamChunk {
	if chunk.Type != "data" {
		return chunk
	}
	if chunk.Text != "" {
		if strings.HasPrefix(chunk.Text, *prevText) {
			delta := chunk.Text[len(*prevText):]
			*prevText = chunk.Text
			chunk.Delta = delta
			chunk.Text = ""
		} else {
			*prevText = chunk.Text
			chunk.Delta = ""
		}
	} else if chunk.Delta != "" {
		*prevText += chunk.Delta
	}
	if chunk.Thoughts != "" {
		if strings.HasPrefix(chunk.Thoughts, *prevThoughts) {
			delta := chunk.Thoughts[len(*prevThoughts):]
			*prevThoughts = chunk.Thoughts
			chunk.ThoughtsDelta = delta
			chunk.Thoughts = ""
		} else {
			*prevThoughts = chunk.Thoughts
			chunk.ThoughtsDelta = ""
		}
	} else if chunk.ThoughtsDelta != "" {
		*prevThoughts += chunk.ThoughtsDelta
	}
	return chunk
}

// Server is a Unix domain socket HTTP/SSE server for communication with the local desktop app (e.g. Rust iced) and CLI.
type Server struct {
	cfg         *config.Config
	robinCli    *robin.Client
	sockPath    string
	httpSrv     *http.Server
	store       *WorkspaceStore
	remoteCtrl  RemoteController
	inspectorMu sync.RWMutex
	tasks       *tools.TaskRegistry
	goals       *tools.GoalsStore
	diffs       *tools.DiffTracker

	avatarMu    sync.Mutex
	avatarBytes []byte
	avatarType  string
	avatarURL   string
	avatarSF    singleflightGroup[cachedImage]

	imgCache *imageCache
	imgSF    singleflightGroup[cachedImage]

	mediaMu      sync.Mutex
	mediaGen     uint64
	mediaCache   []proto.AppArtifact
	mediaCacheAt time.Time
	mediaSF      singleflightGroup[[]proto.AppArtifact]

	notebooksCache   ttlCache[[]proto.RemoteNotebook]
	schedulesCache   ttlCache[[]proto.RemoteSchedule]
	recommendedCache ttlCache[[]proto.RecommendedSchedule]
	libraryCache     ttlCache[[]proto.AppArtifact]
	skillsCache      ttlCache[*proto.ListSkillsResult]
	importsCache     ttlCache[[]proto.ImportEntry]
	vegaTasksCache   ttlCache[*proto.ListVegaTasksResult]
	vegaRunsCache    ttlCache[*proto.ListVegaTaskRunsResult]

	// Used in tests to shorten the polling interval for premature EOF turn recovery (0 defaults to 800ms).
	eofRecoverDelay time.Duration
}

func NewServer(cfg *config.Config, robinCli *robin.Client, sockPath string) *Server {
	s := &Server{
		cfg:      cfg,
		robinCli: robinCli,
		sockPath: sockPath,
		store:    newWorkspaceStore(),
		imgCache: newImageCache(64<<20, 128, 10*time.Minute),
		tasks:    tools.NewTaskRegistry(),
		goals:    tools.NewGoalsStore(),
		diffs:    tools.NewDiffTracker(),
	}
	mux := http.NewServeMux()
	mux.HandleFunc("GET /health", s.handleHealth)
	mux.HandleFunc("GET /v1/profile", s.handleGetProfile)
	mux.HandleFunc("GET /v1/profile/avatar", s.handleGetAvatar)
	mux.HandleFunc("GET /v1/proxy", s.handleGetProxy)
	mux.HandleFunc("PATCH /v1/proxy", s.handlePatchProxy)
	mux.HandleFunc("POST /v1/proxy/test", s.handleTestProxy)
	mux.HandleFunc("GET /v1/browser", s.handleGetBrowser)
	mux.HandleFunc("PATCH /v1/browser", s.handlePatchBrowser)
	mux.HandleFunc("GET /v1/accounts", s.handleListAccounts)
	mux.HandleFunc("POST /v1/accounts/ensure", s.handleEnsureAccountDaemon)
	mux.HandleFunc("POST /v1/accounts/login", s.handleAccountLogin)
	mux.HandleFunc("GET /v1/usage", s.handleGetUsage)
	mux.HandleFunc("GET /v1/quota", s.handleCheckGeminiQuota)
	mux.HandleFunc("GET /v1/skills", s.handleListSkills)
	mux.HandleFunc("PATCH /v1/skills/{id}", s.handleSetSkillEnabled)
	mux.HandleFunc("GET /v1/imports", s.handleListImports)
	mux.HandleFunc("DELETE /v1/imports/{id}", s.handleDeleteImport)
	mux.HandleFunc("GET /v1/preferences", s.handleGetPreferences)
	mux.HandleFunc("PATCH /v1/preferences", s.handlePatchPreferences)
	mux.HandleFunc("GET /v1/models", s.handleGetModels)
	mux.HandleFunc("GET /v1/tos", s.handleGetTermsOfService)
	mux.HandleFunc("POST /v1/tos/accept", s.handleAcceptTermsOfService)
	mux.HandleFunc("GET /v1/bots", s.handleListBots)
	mux.HandleFunc("GET /v1/devices", s.handleListDevices)
	mux.HandleFunc("GET /v1/remote/status", s.handleGetRemoteStatus)
	mux.HandleFunc("GET /v1/remote/events", s.handleRemoteEvents)
	mux.HandleFunc("POST /v1/remote/toggle", s.handleToggleRemote)
	mux.HandleFunc("POST /v1/remote/register", s.handleRegisterRemote)
	mux.HandleFunc("POST /v1/remote/sessions/ensure", s.handleEnsureRemoteSession)
	mux.HandleFunc("POST /v1/remote/folders", s.handleAddRemoteFolder)
	mux.HandleFunc("DELETE /v1/remote/folders", s.handleRemoveRemoteFolder)
	mux.HandleFunc("GET /v1/computer-use", s.handleGetComputerUse)
	mux.HandleFunc("PATCH /v1/computer-use", s.handlePatchComputerUse)
	mux.HandleFunc("PUT /v1/computer-use/live-key", s.handleSetLiveKey)
	mux.HandleFunc("DELETE /v1/computer-use/live-key", s.handleClearLiveKey)
	mux.HandleFunc("PUT /v1/computer-use/chrome-key", s.handleSetChromeKey)
	mux.HandleFunc("DELETE /v1/computer-use/chrome-key", s.handleClearChromeKey)
	mux.HandleFunc("GET /v1/computer-use/apps", s.handleListComputerUseApps)
	mux.HandleFunc("POST /v1/computer-use/consent", s.handleComputerUseConsent)
	mux.HandleFunc("POST /v1/computer-use/control", s.handleComputerUseControl)
	mux.HandleFunc("GET /v1/conversations", s.handleListConversations)
	mux.HandleFunc("GET /v1/conversations/search", s.handleSearchConversations)
	mux.HandleFunc("POST /v1/conversations/batch-pin", s.handleBatchPinConversations)
	mux.HandleFunc("GET /v1/conversations/{id}/turns", s.handleListTurns)
	mux.HandleFunc("POST /v1/conversations/{id}/share", s.handleShareConversation)
	mux.HandleFunc("POST /v1/conversations/{id}/branch", s.handleBranchConversation)
	mux.HandleFunc("PATCH /v1/conversations/{id}", s.handleRenameConversation)
	mux.HandleFunc("PATCH /v1/conversations/{id}/subagent", s.handlePatchSubagentMeta)
	mux.HandleFunc("DELETE /v1/conversations/{id}", s.handleDeleteConversation)
	mux.HandleFunc("POST /v1/feedback", s.handleFeedback)
	mux.HandleFunc("GET /v1/notebooks", s.handleListNotebooks)
	mux.HandleFunc("POST /v1/notebooks", s.handleUpsertNotebook)
	mux.HandleFunc("POST /v1/notebooks/{id}/conversations", s.handleAddNotebookConversation)
	mux.HandleFunc("DELETE /v1/notebooks/{id}", s.handleDeleteNotebook)
	mux.HandleFunc("GET /v1/schedules", s.handleListSchedules)
	mux.HandleFunc("POST /v1/schedules", s.handleCreateSchedule)
	mux.HandleFunc("POST /v1/schedules/recommended", s.handleAddRecommendedSchedule)
	mux.HandleFunc("PATCH /v1/schedules/{id}", s.handlePatchSchedule)
	mux.HandleFunc("DELETE /v1/schedules/{id}", s.handleDeleteSchedule)
	mux.HandleFunc("POST /v1/schedules/{id}/run", s.handleRunScheduleNow)
	mux.HandleFunc("GET /v1/library", s.handleListLibrary)
	mux.HandleFunc("GET /v1/library/image", s.handleProxyLibraryImage)
	mux.HandleFunc("GET /v1/local/file", s.handleGetLocalFile)
	mux.HandleFunc("GET /v1/media/download", s.handleDownloadMedia)
	mux.HandleFunc("GET /v1/agent/monothread", s.handleGetAgentMonothread)
	mux.HandleFunc("GET /v1/agent/tasks", s.handleListAgentTasks)
	mux.HandleFunc("GET /v1/agent/runs", s.handleListAgentRuns)
	mux.HandleFunc("GET /v1/agent/runs/{id}", s.handleGetAgentRun)
	mux.HandleFunc("POST /v1/agent/task-action", s.handleApplyAgentTaskAction)
	mux.HandleFunc("POST /v1/chat/stream", s.handleChatStream)
	mux.HandleFunc("POST /v1/chat/abort", s.handleChatAbort)
	s.registerInspectorRoutes(mux)
	s.registerSwarmRoutes(mux)

	s.httpSrv = &http.Server{
		Handler:           mux,
		ReadHeaderTimeout: 10 * time.Second,
	}
	return s
}

// Serve binds the Unix domain socket and serves requests until ctx is canceled.
func (s *Server) Serve(ctx context.Context) error {
	if err := os.MkdirAll(filepath.Dir(s.sockPath), 0o700); err != nil {
		return fmt.Errorf("failed to create socket directory: %w", err)
	}
	if conn, dialErr := net.DialTimeout("unix", s.sockPath, 300*time.Millisecond); dialErr == nil {
		_ = conn.Close()
		return fmt.Errorf("local socket (%s) is already in use by a running daemon", s.sockPath)
	}
	if err := os.Remove(s.sockPath); err != nil && !errors.Is(err, os.ErrNotExist) {
		return fmt.Errorf("failed to remove existing socket file (%s): %w", s.sockPath, err)
	}

	ln, err := net.Listen("unix", s.sockPath)
	if err != nil {
		return fmt.Errorf("failed to bind local socket (%s): %w", s.sockPath, err)
	}
	if err := os.Chmod(s.sockPath, 0o600); err != nil {
		_ = ln.Close()
		_ = os.Remove(s.sockPath)
		return fmt.Errorf("failed to set permissions on local socket (%s): %w", s.sockPath, err)
	}

	go s.store.RunScheduler(ctx, s.robinCli)

	go func() {
		<-ctx.Done()
		shutCtx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
		defer cancel()
		_ = s.httpSrv.Shutdown(shutCtx)
		_ = os.Remove(s.sockPath)
	}()

	fmt.Printf("[localapi] started local IPC socket server: %s\n", s.sockPath)
	err = s.httpSrv.Serve(ln)
	if errors.Is(err, http.ErrServerClosed) {
		return nil
	}
	return err
}

const maxJSONBodyBytes = 2 << 20

func decodeJSONBody(w http.ResponseWriter, r *http.Request, dst any) error {
	r.Body = http.MaxBytesReader(w, r.Body, maxJSONBodyBytes)
	return json.NewDecoder(r.Body).Decode(dst)
}

func writeDecodeError(w http.ResponseWriter, err error) {
	var maxErr *http.MaxBytesError
	if errors.As(err, &maxErr) {
		writeError(w, http.StatusRequestEntityTooLarge, fmt.Errorf("request body exceeds max size (%d bytes)", maxJSONBodyBytes))
		return
	}
	writeError(w, http.StatusBadRequest, err)
}

func (s *Server) requireRobinClient(w http.ResponseWriter) bool {
	if s.robinCli == nil {
		writeError(w, http.StatusServiceUnavailable, fmt.Errorf("remote Gemini client is not initialized"))
		return false
	}
	return true
}

func sanitizeImageContentType(ct string) string {
	mediaType := strings.TrimSpace(ct)
	if idx := strings.Index(mediaType, ";"); idx >= 0 {
		mediaType = strings.TrimSpace(mediaType[:idx])
	}
	lower := strings.ToLower(mediaType)
	if !strings.HasPrefix(lower, "image/") || lower == "image/svg+xml" {
		return "application/octet-stream"
	}
	return mediaType
}

func writeJSON(w http.ResponseWriter, status int, v any) {
	w.Header().Set("Content-Type", "application/json; charset=utf-8")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(v)
}

func writeError(w http.ResponseWriter, status int, err error) {
	if robin.IsTermsOfServiceRequiredError(err) {
		writeJSON(w, status, map[string]any{
			"error":       err.Error(),
			"code":        "TOS_REQUIRED",
			"grpc_status": 9,
		})
		return
	}
	writeJSON(w, status, map[string]string{"error": err.Error()})
}

func (s *Server) handleHealth(w http.ResponseWriter, r *http.Request) {
	writeJSON(w, http.StatusOK, map[string]any{
		"ok":          true,
		"device_id":   s.cfg.DeviceID,
		"device_name": s.cfg.DeviceName,
		"socket":      s.sockPath,
	})
}
