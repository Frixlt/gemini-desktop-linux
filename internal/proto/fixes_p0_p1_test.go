package proto

import (
	"fmt"
	"testing"
)

func TestExtractActionCardConfirmation_RejectsFalsePositivesWithoutPlaceholder(t *testing.T) {
	// Arbitrary nested protobuf field with approve-like ("ok", "yes", "run") and
	// deny-like ("no", "skip", "stop") words, without placeholder or command structure.
	nested := NewBuilder()
	nested.AppendString(1, "ok")
	nested.AppendString(2, "no")
	nested.AppendString(3, "Some thought discussing whether to continue or skip")

	container := NewBuilder()
	container.AppendMessage(1, nested.Bytes())

	mr := NewBuilder()
	mr.AppendString(1, "rc_fp_1")
	mr.AppendString(4, "Regular assistant response text")
	mr.AppendMessage(5, container.Bytes())

	decoded := decodeModelResponse(mr.Bytes())
	if decoded.ConfirmationRequest != nil {
		t.Fatalf("expected nil ConfirmationRequest without placeholder or action structure, got %+v", decoded.ConfirmationRequest)
	}

	// Same words WITH explicit command/payload structure should still be detected.
	withCmd := NewBuilder()
	withCmd.AppendString(1, "Run tool?")
	withCmd.AppendString(2, "Approve this action")
	withCmd.AppendString(3, `{"cmd":"ls -la"}`)
	withCmd.AppendString(4, "Allow")
	withCmd.AppendString(5, "Cancel")

	mrValid := NewBuilder()
	mrValid.AppendString(1, "rc_valid_1")
	mrValid.AppendString(4, "Please review")
	mrValid.AppendMessage(5, withCmd.Bytes())

	decodedValid := decodeModelResponse(mrValid.Bytes())
	if decodedValid.ConfirmationRequest == nil {
		t.Fatal("expected ConfirmationRequest when explicit approve/deny and command payload are present")
	}
	if decodedValid.ConfirmationRequest.Command != `{"cmd":"ls -la"}` {
		t.Fatalf("unexpected command: %q", decodedValid.ConfirmationRequest.Command)
	}
}

func TestCollectConfirmationCardStrings_ScopesDetailsLabelPerBranch(t *testing.T) {
	branchA := NewBuilder()
	branchA.AppendString(1, "Details")

	branchB := NewBuilder()
	branchB.AppendString(1, "Harmless sibling description")

	root := NewBuilder()
	root.AppendMessage(1, branchA.Bytes())
	root.AppendMessage(2, branchB.Bytes())

	var card ToolConfirmation
	budget := cardTraversalBudget{
		nodesLeft: maxConfirmationCardNodes,
		bytesLeft: maxConfirmationCardBytes,
	}
	collectConfirmationCardStrings(root.Bytes(), 0, &card, false, &budget)

	if card.Command != "" {
		t.Fatalf("expected sawDetailsLabel not to leak across sibling branches, got Command=%q", card.Command)
	}
	if card.Title != "Harmless sibling description" {
		t.Fatalf("expected sibling text to be classified as Title, got %q", card.Title)
	}
}

func TestLooksLikeCardIdentifier_AllowsLongPaths(t *testing.T) {
	cases := []struct {
		in   string
		want bool
	}{
		{"/home/frixit/Projects/gemini-desktop-linux/internal/proto/chat.go", false},
		{`C:\Users\frixit\Documents\long_filename.txt`, false},
		{"very_long_config_filename.yaml", false},
		{"./relative/path/to/script.sh", false},
		{"rc_action_card_1234567890", true},
		{"abcdef0123456789abcdef0123456789", true},
		{"https://example.invalid/foo", true},
	}
	for _, tc := range cases {
		if got := looksLikeCardIdentifier(tc.in); got != tc.want {
			t.Errorf("looksLikeCardIdentifier(%q) = %v, want %v", tc.in, got, tc.want)
		}
	}
}

func TestCollectConfirmationCardStrings_RespectsTraversalBudget(t *testing.T) {
	root := NewBuilder()
	for i := 0; i < maxConfirmationCardNodes+100; i++ {
		child := NewBuilder()
		child.AppendString(1, fmt.Sprintf("node %d", i))
		root.AppendMessage(1, child.Bytes())
	}

	var card ToolConfirmation
	budget := cardTraversalBudget{
		nodesLeft: maxConfirmationCardNodes,
		bytesLeft: maxConfirmationCardBytes,
	}
	collectConfirmationCardStrings(root.Bytes(), 0, &card, false, &budget)

	if budget.nodesLeft < 0 {
		t.Fatalf("expected nodesLeft >= 0, got %d", budget.nodesLeft)
	}
	if budget.nodesLeft != 0 {
		t.Fatalf("expected traversal budget to be exhausted at 0, got %d", budget.nodesLeft)
	}
}

func TestDecodeStatusUpdateResponseDetail_Field10EmptyPreservesField9(t *testing.T) {
	tc1 := NewBuilder()
	tc1.AppendString(5, "run_command")
	tc1.AppendString(9, "tool-id-9")
	tc1.AppendString(10, "")

	tc2 := NewBuilder()
	tc2.AppendString(5, "view_file")
	tc2.AppendString(9, "old-id")
	tc2.AppendString(10, "tool-id-10")

	remy := NewBuilder()
	remy.AppendMessage(1, tc1.Bytes())
	remy.AppendMessage(1, tc2.Bytes())

	resp := NewBuilder()
	resp.AppendMessage(13, remy.Bytes())

	_, _, acts := decodeStatusUpdateResponseDetail(resp.Bytes())
	if len(acts) != 2 {
		t.Fatalf("expected 2 activities, got %d: %+v", len(acts), acts)
	}
	if acts[0].ID != "tool-id-9" {
		t.Fatalf("expected empty field 10 to preserve field 9 ID %q, got %q", "tool-id-9", acts[0].ID)
	}
	if acts[1].ID != "tool-id-10" {
		t.Fatalf("expected non-empty field 10 to overwrite field 9 ID with %q, got %q", "tool-id-10", acts[1].ID)
	}
}
