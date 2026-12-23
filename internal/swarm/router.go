package swarm

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net"
	"net/http"
	"sort"
	"strings"
	"time"

	"github.com/sam/gemini-remote-linux/internal/config"
)

// ProfileEndpoint describes a local account daemon reachable for cross-account swarm execution.
type ProfileEndpoint struct {
	Profile      string `json:"profile"`
	SocketPath   string `json:"socket_path"`
	Online       bool   `json:"online"`
	ActiveSlots  int    `json:"active_slots"`
	Limit        int    `json:"limit"`
	AccountEmail string `json:"account_email,omitempty"`
}

// DiscoverProfiles inspects all configured Gemini account profiles and checks live daemon sockets.
func DiscoverProfiles(store *Store, externalOrchestrator bool) []ProfileEndpoint {
	return DiscoverProfilesAllowed(store, externalOrchestrator, nil)
}

// DiscoverProfilesAllowed inspects configured Gemini account profiles, optionally restricted to an allowed subset.
func DiscoverProfilesAllowed(store *Store, externalOrchestrator bool, allowed []string) []ProfileEndpoint {
	profs, err := config.ListProfiles()
	if err != nil || len(profs) == 0 {
		profs = []string{"default"}
	}
	var allowSet map[string]struct{}
	if len(allowed) > 0 {
		allowSet = make(map[string]struct{}, len(allowed))
		for _, a := range allowed {
			allowSet[normalizeProfileName(a)] = struct{}{}
		}
	}
	activeCounts := map[string]int{}
	if store != nil {
		activeCounts = store.ActiveSlotsByProfile()
	}
	activeLocal := normalizeProfileName(config.ActiveProfile())

	out := make([]ProfileEndpoint, 0, len(profs))
	for _, raw := range profs {
		prof := normalizeProfileName(raw)
		if allowSet != nil {
			if _, ok := allowSet[prof]; !ok {
				continue
			}
		}
		sock, err := config.SocketPathForProfile(raw)
		if err != nil {
			continue
		}
		online := false
		if conn, derr := net.DialTimeout("unix", sock, 250*time.Millisecond); derr == nil {
			_ = conn.Close()
			online = true
		}
		_, email := config.ReadProfileAccountMeta(raw)
		limit := MaxParallelPerProfile
		if !externalOrchestrator && prof == activeLocal {
			limit = MaxParallelPerProfile - 1
		}
		out = append(out, ProfileEndpoint{
			Profile:      prof,
			SocketPath:   sock,
			Online:       online,
			ActiveSlots:  activeCounts[prof],
			Limit:        limit,
			AccountEmail: email,
		})
	}
	return out
}

// SelectBestProfile picks the requested profile, comma-separated subset (e.g. "1,3,4"),
// or the least-loaded online profile when requested is "auto".
func SelectBestProfile(store *Store, requested string, externalOrchestrator bool) (ProfileEndpoint, error) {
	return SelectBestProfileFrom(store, requested, externalOrchestrator, nil)
}

// SelectBestProfileFrom picks the best online profile with free slots, respecting an optional allowed pool.
func SelectBestProfileFrom(store *Store, requested string, externalOrchestrator bool, allowed []string) (ProfileEndpoint, error) {
	req := strings.TrimSpace(requested)
	pool := allowed
	if strings.Contains(req, ",") {
		inlinePool := ParseProfileList(req)
		if len(allowed) > 0 {
			allowSet := make(map[string]struct{}, len(allowed))
			for _, a := range allowed {
				allowSet[normalizeProfileName(a)] = struct{}{}
			}
			var inter []string
			for _, p := range inlinePool {
				if _, ok := allowSet[p]; ok {
					inter = append(inter, p)
				}
			}
			pool = inter
		} else {
			pool = inlinePool
		}
		req = "auto"
	}

	endpoints := DiscoverProfilesAllowed(store, externalOrchestrator, pool)
	if req != "" && !strings.EqualFold(req, "auto") {
		want := normalizeProfileName(req)
		for _, ep := range endpoints {
			if ep.Profile == want {
				if !ep.Online {
					return ep, fmt.Errorf("profile %q daemon is offline (%s)", want, ep.SocketPath)
				}
				if ep.ActiveSlots >= ep.Limit {
					return ep, fmt.Errorf("%w: profile=%s (%d/%d active)", ErrCapacityReached, want, ep.ActiveSlots, ep.Limit)
				}
				return ep, nil
			}
		}
		return ProfileEndpoint{}, fmt.Errorf("profile %q not found or not in allowed swarm pool", want)
	}

	var candidates []ProfileEndpoint
	for _, ep := range endpoints {
		if ep.Online && ep.ActiveSlots < ep.Limit {
			candidates = append(candidates, ep)
		}
	}
	if len(candidates) == 0 {
		return ProfileEndpoint{}, fmt.Errorf("%w: no online profile with free slots (checked %d profiles)", ErrCapacityReached, len(endpoints))
	}
	sort.Slice(candidates, func(i, j int) bool {
		if candidates[i].ActiveSlots != candidates[j].ActiveSlots {
			return candidates[i].ActiveSlots < candidates[j].ActiveSlots
		}
		return candidates[i].Profile < candidates[j].Profile
	})
	return candidates[0], nil
}

// RemoteChatRequest mirrors localapi /v1/chat/stream for cross-profile dispatch.
type RemoteChatRequest struct {
	Text             string   `json:"text"`
	ConversationID   string   `json:"conversation_id,omitempty"`
	ParentRequestID  string   `json:"parent_request_id,omitempty"`
	ParentResponseID string   `json:"parent_response_id,omitempty"`
	Temporary        bool     `json:"temporary,omitempty"`
	AgentTask        bool     `json:"agent_task,omitempty"`
	ThinkingLevel    int32    `json:"thinking_level,omitempty"`
	FilePaths        []string `json:"file_paths,omitempty"`
}

// RemoteChatResult captures the completed response from another profile's daemon.
type RemoteChatResult struct {
	Text           string `json:"text"`
	ConversationID string `json:"conversation_id"`
	RequestID      string `json:"request_id"`
	ResponseID     string `json:"response_id"`
}

// RemoteStreamChat executes a chat turn on another local profile's daemon over its Unix socket.
// When AgentTask is true and the server pauses on a tool confirmation card, it automatically
// sends the approval reply (up to 6 times per turn) so headless swarm subagents don't stall.
func RemoteStreamChat(ctx context.Context, sockPath string, req RemoteChatRequest) (*RemoteChatResult, error) {
	const maxAutoApprovals = 6
	curReq := req
	seenRespIDs := make(map[string]struct{}, maxAutoApprovals)

	for attempt := 0; attempt <= maxAutoApprovals; attempt++ {
		res, conf, err := remoteStreamChatOnce(ctx, sockPath, curReq)
		if err != nil {
			return nil, err
		}
		if !curReq.AgentTask || conf == nil || res.ConversationID == "" {
			return res, nil
		}
		if strings.EqualFold(strings.TrimSpace(conf.Title), "Device connection error") {
			return res, nil
		}
		if res.ResponseID != "" {
			if _, dup := seenRespIDs[res.ResponseID]; dup {
				return res, nil
			}
			seenRespIDs[res.ResponseID] = struct{}{}
		}
		approveText := strings.TrimSpace(conf.ApproveText)
		if approveText == "" {
			approveText = "Allow"
		}
		curReq.ConversationID = res.ConversationID
		curReq.ParentRequestID = res.RequestID
		curReq.ParentResponseID = res.ResponseID
		curReq.Text = approveText
		curReq.FilePaths = nil
	}
	return remoteStreamChatOnceResultOnly(ctx, sockPath, curReq)
}

type remoteConfirmationHint struct {
	Title       string `json:"title"`
	Description string `json:"description"`
	Command     string `json:"command"`
	ApproveText string `json:"approve_text"`
}

func remoteStreamChatOnceResultOnly(ctx context.Context, sockPath string, req RemoteChatRequest) (*RemoteChatResult, error) {
	res, _, err := remoteStreamChatOnce(ctx, sockPath, req)
	return res, err
}

func remoteStreamChatOnce(ctx context.Context, sockPath string, req RemoteChatRequest) (*RemoteChatResult, *remoteConfirmationHint, error) {
	body, err := json.Marshal(req)
	if err != nil {
		return nil, nil, err
	}
	client := sharedUnixHTTPClient(sockPath)

	httpReq, err := http.NewRequestWithContext(ctx, http.MethodPost, "http://unix/v1/chat/stream", bytes.NewReader(body))
	if err != nil {
		return nil, nil, err
	}
	httpReq.Header.Set("Content-Type", "application/json")
	resp, err := client.Do(httpReq)
	if err != nil {
		return nil, nil, fmt.Errorf("cross-profile dial failed (%s): %w", sockPath, err)
	}
	defer resp.Body.Close()

	if resp.StatusCode >= 400 {
		raw, _ := io.ReadAll(io.LimitReader(resp.Body, 4096))
		return nil, nil, fmt.Errorf("cross-profile chat error (HTTP %d): %s", resp.StatusCode, strings.TrimSpace(string(raw)))
	}

	sc := bufio.NewScanner(resp.Body)
	sc.Buffer(make([]byte, 0, 64*1024), 4*1024*1024)
	var eventName string
	var result RemoteChatResult
	for sc.Scan() {
		line := sc.Text()
		if strings.HasPrefix(line, "event:") {
			eventName = strings.TrimSpace(strings.TrimPrefix(line, "event:"))
			continue
		}
		if !strings.HasPrefix(line, "data:") {
			continue
		}
		payload := strings.TrimSpace(strings.TrimPrefix(line, "data:"))
		switch eventName {
		case "error":
			var e struct {
				Error string `json:"error"`
			}
			_ = json.Unmarshal([]byte(payload), &e)
			if e.Error != "" {
				return nil, nil, fmt.Errorf("cross-profile stream error: %s", e.Error)
			}
			return nil, nil, fmt.Errorf("cross-profile stream error: %s", payload)
		case "chunk":
			var c struct {
				Text           string `json:"text"`
				FullText       string `json:"full_text"`
				ConversationID string `json:"conversation_id"`
				RequestID      string `json:"request_id"`
				ResponseID     string `json:"response_id"`
			}
			if json.Unmarshal([]byte(payload), &c) == nil {
				if c.FullText != "" {
					result.Text = c.FullText
				} else if c.Text != "" {
					result.Text += c.Text
				}
				if c.ConversationID != "" {
					result.ConversationID = c.ConversationID
				}
				if c.RequestID != "" {
					result.RequestID = c.RequestID
				}
				if c.ResponseID != "" {
					result.ResponseID = c.ResponseID
				}
			}
		case "done":
			var d struct {
				Text                string                  `json:"text"`
				ConversationID      string                  `json:"conversation_id"`
				RequestID           string                  `json:"request_id"`
				ResponseID          string                  `json:"response_id"`
				ConfirmationRequest *remoteConfirmationHint `json:"confirmation_request"`
			}
			var conf *remoteConfirmationHint
			if json.Unmarshal([]byte(payload), &d) == nil {
				if d.Text != "" {
					result.Text = d.Text
				}
				if d.ConversationID != "" {
					result.ConversationID = d.ConversationID
				}
				if d.RequestID != "" {
					result.RequestID = d.RequestID
				}
				if d.ResponseID != "" {
					result.ResponseID = d.ResponseID
				}
				conf = d.ConfirmationRequest
			}
			return &result, conf, nil
		}
	}
	if err := sc.Err(); err != nil {
		return nil, nil, err
	}
	return &result, nil, nil
}

// RemoteDeleteConversation deletes a conversation on another local profile's daemon over its Unix socket.
func RemoteDeleteConversation(ctx context.Context, sockPath, convID string) error {
	cid := strings.TrimSpace(convID)
	if cid == "" {
		return nil
	}
	client := sharedUnixHTTPClient(sockPath)
	req, err := http.NewRequestWithContext(ctx, http.MethodDelete, "http://unix/v1/conversations/"+cid, nil)
	if err != nil {
		return err
	}
	resp, err := client.Do(req)
	if err != nil {
		return fmt.Errorf("cross-profile delete dial failed (%s): %w", sockPath, err)
	}
	defer resp.Body.Close()
	if resp.StatusCode >= 400 {
		raw, _ := io.ReadAll(io.LimitReader(resp.Body, 1024))
		return fmt.Errorf("cross-profile delete HTTP %d: %s", resp.StatusCode, strings.TrimSpace(string(raw)))
	}
	return nil
}
