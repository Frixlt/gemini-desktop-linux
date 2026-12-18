package robin

import (
	"context"
	"errors"
	"strings"
	"time"

	"github.com/sam/gemini-remote-linux/internal/proto"
)

const (
	PathGetTermsOfServiceVersion = "/assistant.mobile.robin.RobinService/GetTermsOfServiceVersion"
	PathAcceptTermsOfService     = "/assistant.mobile.robin.RobinService/AcceptTermsOfService"
)

// IsTermsOfServiceRequiredError reports whether err is a RobinService status=9
// (FAILED_PRECONDITION) Terms of Service acceptance error.
func IsTermsOfServiceRequiredError(err error) bool {
	if err == nil {
		return false
	}
	var gerr *grpcStatusError
	if errors.As(err, &gerr) {
		if gerr.status == "9" {
			lower := strings.ToLower(gerr.message + " " + gerr.rawMsg)
			if strings.Contains(lower, "terms of service") || strings.Contains(lower, "tos_out_of_date") {
				return true
			}
		}
	}
	lower := strings.ToLower(err.Error())
	return strings.Contains(lower, "before proceeding, please accept our terms of service") ||
		(strings.Contains(lower, "status=9") && strings.Contains(lower, "terms of service"))
}

// GetTermsOfServiceVersion fetches the current macOS Terms of Service version and copy.
func (c *Client) GetTermsOfServiceVersion(ctx context.Context) (*proto.TermsOfServiceVersionResult, error) {
	reqBytes := proto.EncodeGetTermsOfServiceVersionRequest(c.locale(), c.buildChatMetadata())
	respBytes, err := c.invokeUnary(ctx, PathGetTermsOfServiceVersion, reqBytes)
	if err != nil {
		return nil, err
	}
	return proto.DecodeGetTermsOfServiceVersionResponse(respBytes)
}

// AcceptTermsOfService submits acceptance of the current macOS Terms of Service.
// If both tosVersion and tosVersionNo are 0, it automatically queries GetTermsOfServiceVersion first.
func (c *Client) AcceptTermsOfService(ctx context.Context, tosVersion int32, tosVersionNo int64) error {
	if tosVersion <= 0 && tosVersionNo <= 0 {
		info, err := c.GetTermsOfServiceVersion(ctx)
		if err != nil {
			return err
		}
		if info != nil {
			tosVersion = info.TosVersion
			tosVersionNo = info.TosVersionNo
		}
	}
	if tosVersionNo <= 0 && tosVersion > 0 {
		tosVersionNo = int64(tosVersion)
	}

	reqBytes := proto.EncodeAcceptTermsOfServiceRequest(proto.AcceptTermsOfServiceParams{
		TosVersion:   tosVersion,
		TosVersionNo: tosVersionNo,
		LanguageCode: c.locale(),
		UserAgent:    "grpc-c++/1.62.0 grpc-objc/1.62.0",
		ClientType:   proto.ClientTypeMacOS,
		RequestMeta:  c.buildChatMetadata(),
		ConsentTime:  time.Now().UTC(),
	})
	if _, err := c.invokeUnary(ctx, PathAcceptTermsOfService, reqBytes); err != nil {
		return err
	}
	c.userStatusCache.Invalidate()
	return nil
}
