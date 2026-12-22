package proto

import (
	"fmt"
	"strings"
)

// DecodeCreateSharedConversationResponse extracts the share URL/ID from a create-share-link response.
func DecodeCreateSharedConversationResponse(data []byte) (string, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return "", err
	}
	var shareID, shareURL string
	for _, f := range fields {
		if f.WireType != WireBytes {
			continue
		}
		s := strings.TrimSpace(string(f.Bytes))
		if strings.HasPrefix(s, "https://") {
			shareURL = s
			break
		}
		if f.Num == 1 && s != "" && !strings.ContainsAny(s, "\x00\n\r") {
			shareID = s
		}
		if sub, serr := ParseFields(f.Bytes); serr == nil {
			for _, sf := range sub {
				if sf.WireType == WireBytes {
					ss := strings.TrimSpace(string(sf.Bytes))
					if strings.HasPrefix(ss, "https://") {
						shareURL = ss
						break
					}
				}
			}
		}
	}
	if shareURL != "" {
		return shareURL, nil
	}
	if shareID != "" {
		return "https://gemini.google.com/share/" + shareID, nil
	}
	return "", fmt.Errorf("share URL not found in response")
}

// EncodeWriteFeedbackRequest encodes ClientWriteFeedbackRequest to submit thumbs-up/thumbs-down response feedback.
//
//	1: enum robin_feedback (1 = positive/thumbs up, 2 = negative/thumbs down)
//	2: string comment
//	5: RequestIdentifiers request_identifiers (1=conversation_id, 2=request_id, 3=response_id)
//	8: RequestMetadata metadata
func EncodeWriteFeedbackRequest(metadata []byte, conversationID, requestID, responseID string, positive bool, comment string) []byte {
	ids := NewBuilder()
	ids.AppendString(1, strings.TrimSpace(conversationID))
	ids.AppendString(2, strings.TrimSpace(requestID))
	ids.AppendString(3, strings.TrimSpace(responseID))

	b := NewBuilder()
	if positive {
		b.AppendInt32(1, 1)
	} else {
		b.AppendInt32(1, 2)
	}
	if c := strings.TrimSpace(comment); c != "" {
		b.AppendString(2, c)
	}
	b.AppendMessage(5, ids.Bytes())
	if len(metadata) > 0 {
		b.AppendMessage(8, metadata)
	}
	return b.Bytes()
}
