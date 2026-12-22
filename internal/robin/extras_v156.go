package robin

import (
	"context"
	"crypto/rand"
	"encoding/hex"
	"strings"

	"github.com/sam/gemini-remote-linux/internal/proto"
)

const (
	PathGetMonothreadConversation = "/assistant.mobile.robin.RobinService/GetMonothreadConversation"
	PathListVegaTasks             = "/assistant.mobile.robin.RobinService/ListVegaTasks"
	PathGetVegaTask               = "/assistant.mobile.robin.RobinService/GetVegaTask"
	PathListVegaTaskRuns          = "/assistant.mobile.robin.RobinService/ListVegaTaskRuns"
	PathGetVegaTaskRun            = "/assistant.mobile.robin.RobinService/GetVegaTaskRun"
	PathApplyVegaTaskAction       = "/assistant.mobile.robin.RobinService/ApplyVegaTaskAction"
)

// GetMonothreadConversation retrieves a Gemini 1.156 agent continuous conversation (Monothread).
func (c *Client) GetMonothreadConversation(ctx context.Context, conversationID string, pageSize int32, pageToken string, includeTopicClusters bool) (*proto.MonothreadConversation, error) {
	reqBytes := proto.EncodeGetMonothreadConversationRequest(c.buildChatMetadata(), conversationID, pageSize, pageToken, includeTopicClusters)
	respBytes, err := c.invokeUnary(ctx, PathGetMonothreadConversation, reqBytes)
	if err != nil {
		return nil, err
	}
	return proto.DecodeGetMonothreadConversationResponse(respBytes)
}

// ListVegaTasks retrieves the list of agent background tasks (1.156).
func (c *Client) ListVegaTasks(ctx context.Context, scheduledOnly bool, pageSize int32, pageToken string) (*proto.ListVegaTasksResult, error) {
	reqBytes := proto.EncodeListVegaTasksRequest(c.buildChatMetadata(), scheduledOnly, pageSize, pageToken)
	respBytes, err := c.invokeUnary(ctx, PathListVegaTasks, reqBytes)
	if err != nil {
		return nil, err
	}
	return proto.DecodeListVegaTasksResponse(respBytes)
}

// GetVegaTask retrieves details for a specific agent task (1.156).
func (c *Client) GetVegaTask(ctx context.Context, taskID string) (*proto.VegaTask, error) {
	reqBytes := proto.EncodeGetVegaTaskRequest(c.buildChatMetadata(), taskID)
	respBytes, err := c.invokeUnary(ctx, PathGetVegaTask, reqBytes)
	if err != nil {
		return nil, err
	}
	return proto.DecodeGetVegaTaskResponse(respBytes)
}

// ListVegaTaskRuns retrieves the run list and progress status for an agent task (1.156).
func (c *Client) ListVegaTaskRuns(ctx context.Context, taskID string, pageSize int32, pageToken string, groupByTask bool) (*proto.ListVegaTaskRunsResult, error) {
	reqBytes := proto.EncodeListVegaTaskRunsRequest(c.buildChatMetadata(), taskID, pageSize, pageToken, groupByTask)
	respBytes, err := c.invokeUnary(ctx, PathListVegaTaskRuns, reqBytes)
	if err != nil {
		return nil, err
	}
	return proto.DecodeListVegaTaskRunsResponse(respBytes)
}

// GetVegaTaskRun retrieves the detailed trajectory steps for a specific agent run instance (1.156).
func (c *Client) GetVegaTaskRun(ctx context.Context, runID string) (*proto.VegaTaskRun, error) {
	reqBytes := proto.EncodeGetVegaTaskRunRequest(c.buildChatMetadata(), runID)
	respBytes, err := c.invokeUnary(ctx, PathGetVegaTaskRun, reqBytes)
	if err != nil {
		return nil, err
	}
	return proto.DecodeGetVegaTaskRunResponse(respBytes)
}

// ApplyVegaTaskAction applies a control action (pause/resume/run_now/delete/stop_run/steer_run/respond_to_input) to an agent task/run (1.156).
func (c *Client) ApplyVegaTaskAction(ctx context.Context, params proto.VegaTaskActionParams) (*proto.VegaTaskActionResult, error) {
	if strings.TrimSpace(params.ClientActionID) == "" {
		var buf [8]byte
		_, _ = rand.Read(buf[:])
		params.ClientActionID = "act_" + hex.EncodeToString(buf[:])
	}
	reqBytes := proto.EncodeApplyVegaTaskActionRequest(c.buildChatMetadata(), params)
	respBytes, err := c.invokeUnary(ctx, PathApplyVegaTaskAction, reqBytes)
	if err != nil {
		return nil, err
	}
	return proto.DecodeApplyVegaTaskActionResponse(respBytes)
}
