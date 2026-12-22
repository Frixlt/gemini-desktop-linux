package proto

import (
	"fmt"
	"os"
	"sort"
	"strings"
)

// UnknownField summarizes a Protobuf tag not explicitly handled by the current decoder.
// It records only the field number, wire type, and size, never raw payload bytes or sensitive text.
type UnknownField struct {
	Num      uint32
	WireType uint8
	Size     int
}

func wireTypeName(wt uint8) string {
	switch wt {
	case WireVarint:
		return "varint"
	case WireFixed64:
		return "fixed64"
	case WireBytes:
		return "bytes"
	case WireFixed32:
		return "fixed32"
	default:
		return fmt.Sprintf("wt%d", wt)
	}
}

// CollectUnknownFields returns sorted summaries of parsed fields whose numbers are not in the known map.
func CollectUnknownFields(fields []Field, known map[uint32]bool) []UnknownField {
	if len(fields) == 0 {
		return nil
	}
	var out []UnknownField
	seen := make(map[uint64]bool)
	for _, f := range fields {
		if known[f.Num] {
			continue
		}
		key := (uint64(f.Num) << 3) | uint64(f.WireType)
		if seen[key] {
			continue
		}
		seen[key] = true
		sz := 0
		if f.WireType == WireBytes {
			sz = len(f.Bytes)
		}
		out = append(out, UnknownField{
			Num:      f.Num,
			WireType: f.WireType,
			Size:     sz,
		})
	}
	sort.Slice(out, func(i, j int) bool {
		if out[i].Num != out[j].Num {
			return out[i].Num < out[j].Num
		}
		return out[i].WireType < out[j].WireType
	})
	return out
}

// FormatUnknownFields serializes unhandled fields into a compact single-line string.
func FormatUnknownFields(unknown []UnknownField) string {
	if len(unknown) == 0 {
		return ""
	}
	parts := make([]string, 0, len(unknown))
	for _, u := range unknown {
		if u.WireType == WireBytes {
			parts = append(parts, fmt.Sprintf("#%d(%s,%dB)", u.Num, wireTypeName(u.WireType), u.Size))
		} else {
			parts = append(parts, fmt.Sprintf("#%d(%s)", u.Num, wireTypeName(u.WireType)))
		}
	}
	return strings.Join(parts, ", ")
}

func debugWireEnabled() bool {
	return os.Getenv("GEMINI_DEBUG_WIRE") == "1"
}

// logUnknownFieldsIfDebug logs a summary of unhandled protocol fields to stderr only when GEMINI_DEBUG_WIRE=1.
func logUnknownFieldsIfDebug(scope string, fields []Field, known map[uint32]bool) {
	if !debugWireEnabled() {
		return
	}
	unk := CollectUnknownFields(fields, known)
	if len(unk) == 0 {
		return
	}
	fmt.Fprintf(os.Stderr, "[proto][unknown] %s unhandled fields detected: %s\n", scope, FormatUnknownFields(unk))
}

var (
	knownProcessQueryRespFields = map[uint32]bool{
		1:                            true, // turn_sequence_number
		extProcessQueryInitialResp:   true, // 1000
		extClientGenerateRespStream:  true, // 1003
		extHalfCloseResp:             true, // 1009
		extContinuationIdentifiersRs: true, // 1014
	}
	knownClientGenerateRespFields = map[uint32]bool{
		1:  true, // repeated ModelResponse
		2:  true, // ResponseIdentifiers
		4:  true, // TitleUpdate
		6:  true, // status_update_response (StatusUpdateResponse)
		9:  true, // is_message_tree_completed
		25: true, // bard_mode_id
		30: true, // model_attribution_name
		34: true, // remote_device_target (SavedRemoteDeviceTarget)
		50: true, // response_timestamp_micros
		51: true, // request_timestamp_micros
		52: true, // model_display_name (1.153)
		53: true, // reply_context (1.153)
		54: true, // m10n_turn_promo_token (1.156)
		55: true, // minichat_v2_routing_decision (1.156)
	}
	knownClientSyncActionFields = map[uint32]bool{
		1:  true, // RefreshConversation
		2:  true, // RefreshConversationsMetadata
		3:  true, // RemoveConversation
		21: true, // RemyUpdateGoal / RefreshConversationsMetadata
		25: true, // WakeUpForRemoteTool
		27: true, // RefreshDeviceStatus
		28: true, // RefreshSkills (1.156)
		29: true, // RefreshSchedules (1.156)
		37: true, // RemyShowTurnResponse (1.156)
		38: true, // RefreshSpace (1.156)
		39: true, // RemyGoalActivity (1.156)
		40: true, // DesktopNotificationPush (1.156)
		41: true, // ConnectConversation (1.156)
		42: true, // UpdateMessageReaction (1.156)
	}
)
