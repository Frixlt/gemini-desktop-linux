package robin

import (
	"errors"
	"testing"
)

func TestIsTermsOfServiceRequiredError(t *testing.T) {
	tosErr := newGRPCStatusError("gRPC error", "9", "Before proceeding, please accept our terms of service.")
	if !IsTermsOfServiceRequiredError(tosErr) {
		t.Fatalf("expected true for %v", tosErr)
	}

	otherErr := newGRPCStatusError("gRPC error", "13", "Dependency RPC failed")
	if IsTermsOfServiceRequiredError(otherErr) {
		t.Fatalf("expected false for %v", otherErr)
	}

	plainErr := errors.New("status=9 (FAILED_PRECONDITION), msg=Before proceeding, please accept our terms of service.")
	if !IsTermsOfServiceRequiredError(plainErr) {
		t.Fatalf("expected true for plain error %v", plainErr)
	}
}
