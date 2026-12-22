package robin

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/computeruse"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"io"
	"net/http"
	"net/url"
	"sort"
	"strings"
	"sync"
	"time"
)

const (
	PathGetUserStatus         = "/assistant.mobile.robin.RobinService/GetUserStatus"
	PathListConversations     = "/assistant.mobile.robin.RobinService/ListConversations"
	PathListConversationTurns = "/assistant.mobile.robin.RobinService/ListConversationTurns"
	PathListBots              = "/assistant.mobile.robin.RobinService/ListBots"
	PathSearchConversations   = "/assistant.mobile.robin.RobinService/SearchConversationHistory"
	PathProcessQuery          = "/assistant.mobile.robin.RobinService/ProcessQuery"
	PathProcessFile           = "/assistant.mobile.robin.RobinService/ProcessFile"
	PathAbortGeneration       = "/assistant.mobile.robin.RobinService/AbortGeneration"
	PathDeleteConversation    = "/assistant.mobile.robin.RobinService/DeleteConversation"
	PathUpdateConversation    = "/assistant.mobile.robin.RobinService/UpdateConversation"
)

// UserProfile holds the signed-in Google account profile and Gemini subscription tier.
type UserProfile struct {
	Name       string `json:"name"`
	GivenName  string `json:"given_name,omitempty"`
	Email      string `json:"email"`
	Picture    string `json:"picture,omitempty"`
	Tier       string `json:"tier,omitempty"`
	DeviceName string `json:"device_name,omitempty"`
	DeviceID   string `json:"device_id,omitempty"`
}

func (c *Client) buildChatMetadata() []byte {
	return proto.EncodeChatRequestMetadata(c.locale(), c.timeZone(), strings.ToUpper(c.cfg.DeviceID))
}

// GetUserStatus retrieves available Gemini models and picker configuration for the current account (5-min TTL cache with in-flight coalescing).
func (c *Client) GetUserStatus(ctx context.Context) (*proto.UserStatusResult, error) {
	return c.userStatusCache.GetOrDo(ctx, 5*time.Minute, func(ctx context.Context) (*proto.UserStatusResult, error) {
		reqBytes := proto.EncodeGetUserStatusRequest(c.buildChatMetadata())
		respBytes, err := c.invokeUnary(ctx, PathGetUserStatus, reqBytes)
		if err != nil {
			return nil, err
		}
		res, err := proto.DecodeGetUserStatusResponse(respBytes)
		if err == nil && c.executor != nil {
			if open, known := res.ComputerUseGate(); open {
				c.executor.ComputerUse().SetEligibility(computeruse.EligibilityYes)
			} else if known {
				c.setClosedComputerUse()
			}
		}
		return res, err
	})
}

// setClosedComputerUse records why Computer Use is unavailable for this account.
// Google rolls out features by locale (English-only as of 2026-12), so non-English locales
// check en-US in the background without spoofing locale settings.
func (c *Client) setClosedComputerUse() {
	guard := c.executor.ComputerUse()
	if strings.HasPrefix(strings.ToLower(c.locale()), "en") {
		guard.SetEligibility(computeruse.EligibilityNo)
		return
	}
	go func() {
		ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
		defer cancel()
		meta := proto.EncodeChatRequestMetadata("en-US", c.timeZone(), strings.ToUpper(c.cfg.DeviceID))
		reason := computeruse.EligibilityNo
		if resp, err := c.invokeUnary(ctx, PathGetUserStatus, proto.EncodeGetUserStatusRequest(meta)); err == nil {
			if res, err := proto.DecodeGetUserStatusResponse(resp); err == nil {
				if open, _ := res.ComputerUseGate(); open {
					reason = computeruse.EligibilityLanguage
				}
			}
		}
		guard.SetEligibility(reason)
	}()
}

// GetUserProfile combines OAuth userinfo and GetUserStatus to return display name, email, avatar URL, and subscription tier (60s TTL cache with in-flight coalescing).
func (c *Client) GetUserProfile(ctx context.Context) (*UserProfile, error) {
	return c.userProfileCache.GetOrDo(ctx, 60*time.Second, func(ctx context.Context) (*UserProfile, error) {
		token, err := c.authMgr.AccessToken(ctx)
		if err != nil {
			return nil, err
		}

		prof := &UserProfile{
			DeviceName: c.cfg.DeviceName,
			DeviceID:   c.cfg.DeviceID,
		}

		var wg sync.WaitGroup
		var mu sync.Mutex
		var firstErr error

		wg.Add(2)
		go func() {
			defer wg.Done()
			req, err := http.NewRequestWithContext(ctx, http.MethodGet, "https://www.googleapis.com/oauth2/v3/userinfo", nil)
			if err != nil {
				mu.Lock()
				firstErr = err
				mu.Unlock()
				return
			}
			req.Header.Set("Authorization", "Bearer "+token)
			resp, err := c.getHTTPClient().Do(req)
			if err != nil {
				mu.Lock()
				firstErr = err
				mu.Unlock()
				return
			}
			defer resp.Body.Close()
			body, rerr := readLimitedBody(resp.Body, maxHTTPResponseBodyBytes)
			if rerr != nil {
				mu.Lock()
				firstErr = fmt.Errorf("userinfo read failed: %w", rerr)
				mu.Unlock()
				return
			}
			if resp.StatusCode != http.StatusOK {
				mu.Lock()
				firstErr = fmt.Errorf("userinfo HTTP %d", resp.StatusCode)
				mu.Unlock()
				return
			}
			var ui struct {
				Name      string `json:"name"`
				GivenName string `json:"given_name"`
				Email     string `json:"email"`
				Picture   string `json:"picture"`
			}
			if json.Unmarshal(body, &ui) == nil {
				mu.Lock()
				prof.Name = ui.Name
				prof.GivenName = ui.GivenName
				prof.Email = ui.Email
				prof.Picture = ui.Picture
				mu.Unlock()
			}
		}()

		go func() {
			defer wg.Done()
			if st, err := c.GetUserStatus(ctx); err == nil && st != nil {
				mu.Lock()
				prof.Tier = st.Tier
				mu.Unlock()
			}
		}()

		wg.Wait()
		if prof.Name == "" && prof.Email == "" && firstErr != nil {
			return nil, firstErr
		}
		return prof, nil
	})
}

// FetchAvatarBytes safely downloads profile avatar bytes and Content-Type from allowed Google image hosts.
func (c *Client) FetchAvatarBytes(ctx context.Context, pictureURL string) ([]byte, string, error) {
	parsed, err := url.Parse(strings.TrimSpace(pictureURL))
	if err != nil || parsed.Scheme != "https" {
		return nil, "", fmt.Errorf("disallowed avatar URL")
	}
	if !isAllowedGoogleImageHost(parsed.Hostname()) {
		return nil, "", fmt.Errorf("disallowed avatar host: %s", parsed.Hostname())
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, parsed.String(), nil)
	if err != nil {
		return nil, "", err
	}
	resp, err := c.getImageClient().Do(req)
	if err != nil {
		return nil, "", err
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		return nil, "", fmt.Errorf("avatar download failed (HTTP %d)", resp.StatusCode)
	}
	data, err := io.ReadAll(io.LimitReader(resp.Body, 2<<20))
	if err != nil {
		return nil, "", err
	}
	ct := resp.Header.Get("Content-Type")
	if ct == "" {
		ct = "image/jpeg"
	}
	return data, ct, nil
}

// ListConversations retrieves the conversation list for the current account.
func (c *Client) ListConversations(ctx context.Context, pageSize int32, pageToken string) (*proto.ListConversationsResult, error) {
	reqBytes := proto.EncodeListConversationsRequest(c.buildChatMetadata(), pageSize, pageToken)
	respBytes, err := c.invokeUnary(ctx, PathListConversations, reqBytes)
	if err != nil {
		return nil, err
	}
	return proto.DecodeListConversationsResponse(respBytes)
}

// ListConversationsWithFilter retrieves the conversation list using the specified filter.
func (c *Client) ListConversationsWithFilter(ctx context.Context, pageSize int32, pageToken string, filter proto.ListConversationsFilter) (*proto.ListConversationsResult, error) {
	reqBytes := proto.EncodeListConversationsRequestWithFilter(c.buildChatMetadata(), pageSize, pageToken, filter)
	respBytes, err := c.invokeUnary(ctx, PathListConversations, reqBytes)
	if err != nil {
		return nil, err
	}
	return proto.DecodeListConversationsResponse(respBytes)
}

// ListAllConversations fetches pinned, regular, and agent (task) conversations in parallel and merges them in the same order as the original app.
func (c *Client) ListAllConversations(ctx context.Context, pageSize int32) (*proto.ListConversationsResult, error) {
	if pageSize <= 0 {
		pageSize = 50
	}

	var (
		wg        sync.WaitGroup
		pinnedRes *proto.ListConversationsResult
		normalRes *proto.ListConversationsResult
		agentRes  *proto.ListConversationsResult
		normalErr error
	)

	wg.Add(3)
	go func() {
		defer wg.Done()
		pinnedRes, _ = c.ListConversationsWithFilter(ctx, 30, "", proto.ListConversationsFilter{Pinned: true})
	}()
	go func() {
		defer wg.Done()
		normalRes, normalErr = c.ListConversationsWithFilter(ctx, pageSize, "", proto.ListConversationsFilter{IncludeProjects: true})
	}()
	go func() {
		defer wg.Done()
		agentRes, _ = c.ListConversationsWithFilter(ctx, pageSize, "", proto.ListConversationsFilter{IsAgentChat: true})
	}()
	wg.Wait()

	if normalErr != nil {
		return nil, normalErr
	}

	byID := make(map[string]proto.ConversationSummary)
	merge := func(res *proto.ListConversationsResult, forcePinned, forceAgent bool) {
		if res == nil {
			return
		}
		for _, item := range res.Conversations {
			if item.ConversationID == "" || item.Hidden {
				continue
			}
			if forcePinned {
				item.Pinned = true
			}
			if forceAgent {
				item.IsAgentChat = true
			}
			if existing, ok := byID[item.ConversationID]; ok {
				if item.Title != "" && existing.Title == "" {
					existing.Title = item.Title
				}
				existing.Pinned = existing.Pinned || item.Pinned
				existing.IsAgentChat = existing.IsAgentChat || item.IsAgentChat
				if item.AgentChatStatus != 0 && existing.AgentChatStatus == 0 {
					existing.AgentChatStatus = item.AgentChatStatus
				}
				if item.ConversationState != 0 && existing.ConversationState == 0 {
					existing.ConversationState = item.ConversationState
				}
				if item.ConversationType != 0 && existing.ConversationType == 0 {
					existing.ConversationType = item.ConversationType
				}
				existing.HasUnread = existing.HasUnread || item.HasUnread
				existing.InProgress = existing.InProgress || item.InProgress
				if item.TimestampUnix > existing.TimestampUnix {
					existing.TimestampUnix = item.TimestampUnix
				}
				if item.BotID != "" && existing.BotID == "" {
					existing.BotID = item.BotID
				}
				if item.ProjectID != "" && existing.ProjectID == "" {
					existing.ProjectID = item.ProjectID
				}
				if item.ParentConversationID != "" && existing.ParentConversationID == "" {
					existing.ParentConversationID = item.ParentConversationID
				}
				byID[item.ConversationID] = existing
			} else {
				byID[item.ConversationID] = item
			}
		}
	}

	merge(pinnedRes, true, false)
	merge(normalRes, false, false)
	merge(agentRes, false, true)

	merged := make([]proto.ConversationSummary, 0, len(byID))
	for _, v := range byID {
		merged = append(merged, v)
	}
	sort.Slice(merged, func(i, j int) bool {
		if merged[i].Pinned != merged[j].Pinned {
			return merged[i].Pinned
		}
		return merged[i].TimestampUnix > merged[j].TimestampUnix
	})

	nextToken := ""
	if normalRes != nil {
		nextToken = normalRes.NextPageToken
	}
	return &proto.ListConversationsResult{
		Conversations: merged,
		NextPageToken: nextToken,
	}, nil
}

// ListBots retrieves the Gem (custom/preset bot) list for the current account.
func (c *Client) ListBots(ctx context.Context) ([]proto.BotSummary, error) {
	reqBytes := proto.EncodeListBotsRequest(c.buildChatMetadata())
	respBytes, err := c.invokeUnary(ctx, PathListBots, reqBytes)
	if err != nil {
		return nil, err
	}
	return proto.DecodeListBotsResponse(respBytes)
}

// SearchConversations performs a server-side full-text search over conversation history.
func (c *Client) SearchConversations(ctx context.Context, query string, pageSize int32) ([]proto.SearchConversationHit, error) {
	reqBytes := proto.EncodeSearchConversationsRequest(c.buildChatMetadata(), query, pageSize)
	respBytes, err := c.invokeUnary(ctx, PathSearchConversations, reqBytes)
	if err != nil {
		return nil, err
	}
	return proto.DecodeSearchConversationsResponse(respBytes)
}

// ListConversationTurns retrieves the request-response turn history for a conversation.
func (c *Client) ListConversationTurns(ctx context.Context, conversationID string, pageSize int32, pageToken string) (*proto.ListConversationTurnsResult, error) {
	reqBytes := proto.EncodeListConversationTurnsRequest(c.buildChatMetadata(), conversationID, pageSize, pageToken)
	respBytes, err := c.invokeUnary(ctx, PathListConversationTurns, reqBytes)
	if err != nil {
		return nil, err
	}
	return proto.DecodeListConversationTurnsResponse(respBytes)
}

// DeleteConversation deletes the specified conversation.
func (c *Client) DeleteConversation(ctx context.Context, conversationID string) error {
	reqBytes := proto.EncodeDeleteConversationRequest(c.buildChatMetadata(), conversationID)
	_, err := c.invokeUnary(ctx, PathDeleteConversation, reqBytes)
	return err
}

// RenameConversation renames a conversation.
func (c *Client) RenameConversation(ctx context.Context, conversationID, title string) error {
	reqBytes := proto.EncodeUpdateConversationTitleRequest(c.buildChatMetadata(), conversationID, title)
	_, err := c.invokeUnary(ctx, PathUpdateConversation, reqBytes)
	return err
}

// PinConversation updates whether a conversation is pinned.
func (c *Client) PinConversation(ctx context.Context, conversationID string, pinned bool) error {
	reqBytes := proto.EncodeUpdateConversationPinnedRequest(c.buildChatMetadata(), conversationID, pinned)
	_, err := c.invokeUnary(ctx, PathUpdateConversation, reqBytes)
	return err
}

// AbortGeneration aborts an in-progress response generation.
func (c *Client) AbortGeneration(ctx context.Context, conversationID, requestID string) error {
	reqBytes := proto.EncodeAbortGenerationRequest(c.buildChatMetadata(), conversationID, requestID)
	_, err := c.invokeUnary(ctx, PathAbortGeneration, reqBytes)
	return err
}

// IsStreamEOFError reports whether err is a network/HTTP2 premature EOF or stream disconnect error rather than cancellation or timeout.
func IsStreamEOFError(err error) bool {
	if err == nil || errors.Is(err, context.Canceled) || errors.Is(err, context.DeadlineExceeded) {
		return false
	}
	if errors.Is(err, io.EOF) || errors.Is(err, io.ErrUnexpectedEOF) {
		return true
	}
	low := strings.ToLower(err.Error())
	return strings.Contains(low, "eof") ||
		strings.Contains(low, "stream error:") ||
		strings.Contains(low, "stream terminated") ||
		strings.Contains(low, "internal_error") ||
		strings.Contains(low, "response body closed") ||
		strings.Contains(low, "connection reset") ||
		strings.Contains(low, "broken pipe")
}
