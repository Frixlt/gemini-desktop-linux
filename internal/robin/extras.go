package robin

import (
	"context"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"sort"
	"strings"
	"sync"
	"time"

	"github.com/sam/gemini-remote-linux/internal/proto"
)

const (
	PathListGeminiNotebooks      = "/assistant.mobile.robin.RobinService/ListGeminiNotebooks"
	PathCreateGbhNotebook        = "/assistant.mobile.robin.RobinService/CreateGbhNotebook"
	PathListRemySchedules        = "/assistant.mobile.robin.RobinService/ListRemySchedules"
	PathListRecommendedSchedules = "/assistant.mobile.robin.RobinService/ListRecommendedSchedules"
	PathDeleteRemySchedule       = "/assistant.mobile.robin.RobinService/DeleteRemySchedule"
	PathExecuteRemySchedule      = "/assistant.mobile.robin.RobinService/ExecuteRemySchedule"
	PathAddRecommendedSchedule   = "/assistant.mobile.robin.RobinService/AddRecommendedSchedule"
	PathListGeminiAppArtifacts   = "/assistant.mobile.robin.RobinService/ListGeminiAppArtifacts"
	PathGetUsageInfo             = "/assistant.mobile.robin.RobinService/GetUsageInfo"
	PathCreateSharedConversation = "/assistant.mobile.robin.RobinService/CreateSharedConversation"
	PathWriteFeedback            = "/assistant.mobile.robin.RobinService/WriteFeedback"
	PathBranchConversation       = "/assistant.mobile.robin.RobinService/BranchConversation"
	PathListSkills               = "/assistant.mobile.robin.RobinService/ListSkills"
	PathSetSkillEnabled          = "/assistant.mobile.robin.RobinService/SetSkillEnabled"
	PathCheckGeminiQuota         = "/assistant.mobile.robin.RobinService/CheckGeminiQuota"
	PathBatchPinConversations    = "/assistant.mobile.robin.RobinService/BatchPinConversations"
	PathListImports              = "/assistant.mobile.robin.RobinService/ListImports"
	PathDeleteImport             = "/assistant.mobile.robin.RobinService/DeleteImport"
)

// ListGeminiNotebooks retrieves the user's Gemini notebooks stored on the server.
func (c *Client) ListGeminiNotebooks(ctx context.Context) ([]proto.RemoteNotebook, error) {
	reqBytes := proto.EncodeListGeminiNotebooksRequest(c.buildChatMetadata())
	respBytes, err := c.invokeUnary(ctx, PathListGeminiNotebooks, reqBytes)
	if err != nil {
		return nil, err
	}
	return proto.DecodeListGeminiNotebooksResponse(respBytes)
}

// CreateGbhNotebook attempts to create a new Gemini notebook on the server.
func (c *Client) CreateGbhNotebook(ctx context.Context, title string) (*proto.RemoteNotebook, error) {
	reqBytes := proto.EncodeCreateGbhNotebookRequest(c.buildChatMetadata(), title)
	respBytes, err := c.invokeUnary(ctx, PathCreateGbhNotebook, reqBytes)
	if err != nil {
		return nil, err
	}
	return proto.DecodeCreateGbhNotebookResponse(respBytes)
}

// ListRemySchedules retrieves the scheduled tasks registered on the server.
func (c *Client) ListRemySchedules(ctx context.Context) ([]proto.RemoteSchedule, error) {
	reqBytes := proto.EncodeListRemySchedulesRequest(c.buildChatMetadata())
	respBytes, err := c.invokeUnary(ctx, PathListRemySchedules, reqBytes)
	if err != nil {
		return nil, err
	}
	return proto.DecodeListRemySchedulesResponse(respBytes)
}

// ListRecommendedSchedules retrieves recommended scheduled task templates suggested by the server.
func (c *Client) ListRecommendedSchedules(ctx context.Context) ([]proto.RecommendedSchedule, error) {
	reqBytes := proto.EncodeListRecommendedSchedulesRequest(c.buildChatMetadata())
	respBytes, err := c.invokeUnary(ctx, PathListRecommendedSchedules, reqBytes)
	if err != nil {
		return nil, err
	}
	return proto.DecodeListRecommendedSchedulesResponse(respBytes)
}

// DeleteRemySchedule deletes a server scheduled task.
func (c *Client) DeleteRemySchedule(ctx context.Context, scheduleID string) error {
	reqBytes := proto.EncodeDeleteRemyScheduleRequest(c.buildChatMetadata(), scheduleID)
	_, err := c.invokeUnary(ctx, PathDeleteRemySchedule, reqBytes)
	return err
}

// ExecuteRemySchedule executes a server scheduled task immediately.
func (c *Client) ExecuteRemySchedule(ctx context.Context, scheduleID string) error {
	reqBytes := proto.EncodeExecuteRemyScheduleRequest(c.buildChatMetadata(), scheduleID)
	_, err := c.invokeUnary(ctx, PathExecuteRemySchedule, reqBytes)
	return err
}

// AddRecommendedSchedule adds a recommended schedule template as a user scheduled task.
func (c *Client) AddRecommendedSchedule(ctx context.Context, templateID string) error {
	reqBytes := proto.EncodeAddRecommendedScheduleRequest(c.buildChatMetadata(), templateID)
	_, err := c.invokeUnary(ctx, PathAddRecommendedSchedule, reqBytes)
	return err
}

// ListGeminiAppArtifacts fetches document (Canvas) and media (image) artifacts in parallel and merges them.
func (c *Client) ListGeminiAppArtifacts(ctx context.Context, pageSize int32) ([]proto.AppArtifact, error) {
	if pageSize <= 0 {
		pageSize = 24
	}
	var (
		wg        sync.WaitGroup
		docs      []proto.AppArtifact
		media     []proto.AppArtifact
		docsErr   error
		mediaErr  error
	)
	wg.Add(2)
	go func() {
		defer wg.Done()
		reqBytes := proto.EncodeListGeminiAppArtifactsRequest(c.buildChatMetadata(), pageSize, false)
		respBytes, err := c.invokeUnary(ctx, PathListGeminiAppArtifacts, reqBytes)
		if err != nil {
			docsErr = err
			return
		}
		docs, docsErr = proto.DecodeListGeminiAppArtifactsResponse(respBytes, false)
	}()
	go func() {
		defer wg.Done()
		reqBytes := proto.EncodeListGeminiAppArtifactsRequest(c.buildChatMetadata(), pageSize, true)
		respBytes, err := c.invokeUnary(ctx, PathListGeminiAppArtifacts, reqBytes)
		if err != nil {
			mediaErr = err
			return
		}
		media, mediaErr = proto.DecodeListGeminiAppArtifactsResponse(respBytes, true)
	}()
	wg.Wait()

	if docsErr != nil && mediaErr != nil {
		return nil, docsErr
	}
	merged := make([]proto.AppArtifact, 0, len(docs)+len(media))
	merged = append(merged, docs...)
	merged = append(merged, media...)
	merged = dedupAppArtifacts(merged)
	sort.Slice(merged, func(i, j int) bool {
		return merged[i].CreatedAtUnix > merged[j].CreatedAtUnix
	})
	return merged, nil
}

// dedupAppArtifacts removes duplicate artifacts when merging document and media artifacts.
func dedupAppArtifacts(items []proto.AppArtifact) []proto.AppArtifact {
	if len(items) <= 1 {
		return items
	}
	indexByKey := make(map[string]int, len(items))
	out := make([]proto.AppArtifact, 0, len(items))
	for _, it := range items {
		keys := make([]string, 0, 3)
		if it.ID != "" && it.ResponseID != "" {
			keys = append(keys, "id:"+it.ID)
		}
		if it.URL != "" {
			keys = append(keys, "url:"+it.Kind+"|"+it.ConversationID+"|"+it.URL)
		}
		if it.ConversationID != "" {
			keys = append(keys, fmt.Sprintf("meta:%s|%s|%s|%d", it.Kind, it.ConversationID, it.Title, it.CreatedAtUnix))
		}
		matchedIdx := -1
		for _, k := range keys {
			if idx, ok := indexByKey[k]; ok {
				matchedIdx = idx
				break
			}
		}
		if matchedIdx >= 0 {
			existing := out[matchedIdx]
			if existing.ContentPreview == "" && it.ContentPreview != "" {
				existing.ContentPreview = it.ContentPreview
			}
			if existing.URL == "" && it.URL != "" {
				existing.URL = it.URL
			}
			if existing.CreatedAtUnix == 0 && it.CreatedAtUnix > 0 {
				existing.CreatedAtUnix = it.CreatedAtUnix
			}
			out[matchedIdx] = existing
			for _, k := range keys {
				indexByKey[k] = matchedIdx
			}
			continue
		}
		idx := len(out)
		out = append(out, it)
		for _, k := range keys {
			indexByKey[k] = idx
		}
	}
	return out
}

// ListGeminiMediaArtifacts retrieves only generated image (media) artifacts from the server library.
func (c *Client) ListGeminiMediaArtifacts(ctx context.Context, pageSize int32) ([]proto.AppArtifact, error) {
	if pageSize <= 0 {
		pageSize = 60
	}
	reqBytes := proto.EncodeListGeminiAppArtifactsRequest(c.buildChatMetadata(), pageSize, true)
	respBytes, err := c.invokeUnary(ctx, PathListGeminiAppArtifacts, reqBytes)
	if err != nil {
		return nil, err
	}
	items, err := proto.DecodeListGeminiAppArtifactsResponse(respBytes, true)
	if err != nil {
		return nil, err
	}
	return dedupAppArtifacts(items), nil
}

// GetUsageInfo retrieves usage quota information for the current account.
func (c *Client) GetUsageInfo(ctx context.Context) (*proto.UsageInfo, error) {
	reqBytes := proto.EncodeGetUsageInfoRequest(c.buildChatMetadata())
	respBytes, err := c.invokeUnary(ctx, PathGetUsageInfo, reqBytes)
	if err != nil {
		return nil, err
	}
	return proto.DecodeGetUsageInfoResponse(respBytes)
}

// CreateSharedConversation creates a share link for a conversation.
func (c *Client) CreateSharedConversation(ctx context.Context, conversationID, title string) (string, error) {
	reqBytes := proto.EncodeCreateSharedConversationRequest(c.buildChatMetadata(), conversationID, title)
	respBytes, err := c.invokeUnary(ctx, PathCreateSharedConversation, reqBytes)
	if err != nil {
		return "", err
	}
	return proto.DecodeCreateSharedConversationResponse(respBytes)
}

// WriteFeedback submits thumbs-up/thumbs-down feedback for a model response.
func (c *Client) WriteFeedback(ctx context.Context, conversationID, requestID, responseID string, positive bool, comment string) error {
	reqBytes := proto.EncodeWriteFeedbackRequest(c.buildChatMetadata(), conversationID, requestID, responseID, positive, comment)
	_, err := c.invokeUnary(ctx, PathWriteFeedback, reqBytes)
	return err
}

// MarkConversationUnread attempts to mark a conversation as unread on the server.
func (c *Client) MarkConversationUnread(ctx context.Context, conversationID string, unread bool) error {
	reqBytes := proto.EncodeUpdateConversationUnreadRequest(c.buildChatMetadata(), conversationID, unread)
	_, err := c.invokeUnary(ctx, PathUpdateConversation, reqBytes)
	return err
}

// BranchConversation branches a new conversation from a specific turn (requestID, responseID) of an existing one.
func (c *Client) BranchConversation(ctx context.Context, conversationID, requestID, responseID string) (*proto.ConversationSummary, error) {
	reqBytes := proto.EncodeBranchConversationRequest(c.buildChatMetadata(), conversationID, requestID, responseID)
	respBytes, err := c.invokeUnary(ctx, PathBranchConversation, reqBytes)
	if err != nil {
		return nil, err
	}
	return proto.DecodeBranchConversationResponse(respBytes)
}

// ListSkills retrieves the user skills registered on the server.
func (c *Client) ListSkills(ctx context.Context, includeContent bool, pageSize int32, pageToken string) (*proto.ListSkillsResult, error) {
	if pageSize <= 0 {
		pageSize = 50
	}
	reqBytes := proto.EncodeListSkillsRequest(c.buildChatMetadata(), includeContent, pageSize, pageToken)
	respBytes, err := c.invokeUnary(ctx, PathListSkills, reqBytes)
	if err != nil {
		return nil, err
	}
	return proto.DecodeListSkillsResponse(respBytes)
}

// SetSkillEnabled toggles a server skill between enabled and disabled.
func (c *Client) SetSkillEnabled(ctx context.Context, skillID string, enabled bool) (*proto.RemoteSkill, error) {
	reqBytes := proto.EncodeSetSkillEnabledRequest(c.buildChatMetadata(), skillID, enabled)
	respBytes, err := c.invokeUnary(ctx, PathSetSkillEnabled, reqBytes)
	if err != nil {
		return nil, err
	}
	return proto.DecodeSetSkillEnabledResponse(respBytes)
}

// CheckGeminiQuota queries real-time remaining quota per model/action via the CheckGeminiQuota RPC.
func (c *Client) CheckGeminiQuota(ctx context.Context, contexts []proto.QuotaContext) (*proto.GeminiQuotaResult, error) {
	reqBytes := proto.EncodeCheckGeminiQuotaRequest(c.buildChatMetadata(), contexts, time.Now().UnixMilli())
	respBytes, err := c.invokeUnary(ctx, PathCheckGeminiQuota, reqBytes)
	if err != nil {
		return nil, err
	}
	return proto.DecodeCheckGeminiQuotaResponse(respBytes)
}

// BatchPinConversations pins or unpins multiple conversations at once (1.153).
func (c *Client) BatchPinConversations(ctx context.Context, conversationIDs []string, pinned bool) error {
	cleaned := make([]string, 0, len(conversationIDs))
	for _, id := range conversationIDs {
		if s := strings.TrimSpace(id); s != "" {
			cleaned = append(cleaned, s)
		}
	}
	if len(cleaned) == 0 {
		return fmt.Errorf("conversation_id list is empty")
	}
	reqBytes := proto.EncodeBatchPinConversationsRequest(c.buildChatMetadata(), cleaned, pinned)
	_, err := c.invokeUnary(ctx, PathBatchPinConversations, reqBytes)
	return err
}

// ListImports retrieves the history of imported external AI conversations (1.153).
func (c *Client) ListImports(ctx context.Context) ([]proto.ImportEntry, error) {
	reqBytes := proto.EncodeListImportsRequest(c.buildChatMetadata())
	respBytes, err := c.invokeUnary(ctx, PathListImports, reqBytes)
	if err != nil {
		return nil, err
	}
	return proto.DecodeListImportsResponse(respBytes)
}

// DeleteImport deletes a specific external AI import record and its conversation (1.153).
func (c *Client) DeleteImport(ctx context.Context, importID string) error {
	id := strings.TrimSpace(importID)
	if id == "" {
		return fmt.Errorf("import_id is required")
	}
	reqBytes := proto.EncodeDeleteImportRequest(c.buildChatMetadata(), id)
	_, err := c.invokeUnary(ctx, PathDeleteImport, reqBytes)
	return err
}

func isAllowedGoogleImageHost(host string) bool {
	h := strings.ToLower(host)
	return strings.HasSuffix(h, ".googleusercontent.com") ||
		h == "lh3.googleusercontent.com" ||
		strings.HasSuffix(h, ".gstatic.com")
}

func checkGoogleImageRedirect(req *http.Request, via []*http.Request) error {
	if len(via) >= 5 {
		return fmt.Errorf("image redirect limit exceeded")
	}
	if req.URL.Scheme != "https" || !isAllowedGoogleImageHost(req.URL.Hostname()) {
		return fmt.Errorf("disallowed redirect target: %s", req.URL.Hostname())
	}
	// Do not propagate the OAuth token to redirect requests.
	req.Header.Del("Authorization")
	return nil
}

// FetchRemoteImageBytes safely downloads thumbnail bytes from allowed Google image hosts.
func (c *Client) FetchRemoteImageBytes(ctx context.Context, rawURL string) ([]byte, string, error) {
	parsed, err := url.Parse(strings.TrimSpace(rawURL))
	if err != nil || parsed.Scheme != "https" {
		return nil, "", fmt.Errorf("disallowed image URL")
	}
	if !isAllowedGoogleImageHost(parsed.Hostname()) {
		return nil, "", fmt.Errorf("disallowed image host: %s", parsed.Hostname())
	}

	req, err := http.NewRequestWithContext(ctx, http.MethodGet, parsed.String(), nil)
	if err != nil {
		return nil, "", err
	}
	if token, terr := c.authMgr.AccessToken(ctx); terr == nil && token != "" {
		req.Header.Set("Authorization", "Bearer "+token)
	}
	resp, err := c.getImageClient().Do(req)
	if err != nil {
		return nil, "", err
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		return nil, "", fmt.Errorf("image download failed (HTTP %d)", resp.StatusCode)
	}
	data, err := io.ReadAll(io.LimitReader(resp.Body, 8<<20))
	if err != nil {
		return nil, "", err
	}
	ct := resp.Header.Get("Content-Type")
	if ct == "" {
		ct = "image/jpeg"
	}
	return data, ct, nil
}

func isAllowedGoogleFileHost(host string) bool {
	h := strings.ToLower(strings.TrimSpace(host))
	return isAllowedGoogleImageHost(h) ||
		strings.HasSuffix(h, ".googleapis.com") ||
		h == "drive.google.com" ||
		h == "docs.google.com" ||
		strings.HasSuffix(h, ".google.com")
}

// FetchRemoteFileBytes safely downloads model-attached files (e.g., PDFs) using the OAuth token and active proxy (up to 50MB).
func (c *Client) FetchRemoteFileBytes(ctx context.Context, rawURL string) ([]byte, string, error) {
	parsed, err := url.Parse(strings.TrimSpace(rawURL))
	if err != nil || parsed.Scheme != "https" {
		return nil, "", fmt.Errorf("disallowed file URL")
	}
	if !isAllowedGoogleFileHost(parsed.Hostname()) {
		return nil, "", fmt.Errorf("disallowed file host: %s", parsed.Hostname())
	}

	req, err := http.NewRequestWithContext(ctx, http.MethodGet, parsed.String(), nil)
	if err != nil {
		return nil, "", err
	}
	if token, terr := c.authMgr.AccessToken(ctx); terr == nil && token != "" {
		req.Header.Set("Authorization", "Bearer "+token)
	}
	resp, err := c.getImageClient().Do(req)
	if err != nil {
		return nil, "", err
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		return nil, "", fmt.Errorf("file download failed (HTTP %d)", resp.StatusCode)
	}
	data, err := io.ReadAll(io.LimitReader(resp.Body, 50<<20))
	if err != nil {
		return nil, "", err
	}
	ct := resp.Header.Get("Content-Type")
	if ct == "" {
		ct = "application/octet-stream"
	}
	return data, ct, nil
}
