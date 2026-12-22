package proto

import (
	"fmt"
	"os"
)

// DecodeMultiWatchResponseBatchWithActivity extracts ObjectChanges, whether a healthy Punctual WatchResponse
// activity frame (WatchStart/ChangeBatch/Checkpoint) was received, and whether a reconnect is needed due to stream error/close.
func DecodeMultiWatchResponseBatchWithActivity(data []byte) ([]PunctualObjectChange, bool, bool, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, false, false, err
	}
	var out []PunctualObjectChange
	hasWatchActivity := false
	needsReconnect := false
	for _, f := range fields {
		if f.Num == 1 && f.WireType == WireBytes { // MultiWatchResponse
			var streamID int64
			rf, _ := ParseFields(f.Bytes)
			for _, r := range rf {
				if r.Num == 1 && r.WireType == WireVarint {
					streamID = int64(r.Varint)
				} else if r.Num == 2 && r.WireType == WireBytes { // WatchResponse
					wf, _ := ParseFields(r.Bytes)
					for _, w := range wf {
						switch w.Num {
						case 1: // WatchStart
							hasWatchActivity = true
							if debugWireEnabled() {
								fmt.Fprintf(os.Stderr, "[punctual] stream start confirmed (stream=%d)\n", streamID)
							}
						case 2: // ChangeBatch { 1: repeated ObjectChange }
							hasWatchActivity = true
							if w.WireType == WireBytes {
								cbf, _ := ParseFields(w.Bytes)
								matched := false
								for _, cb := range cbf {
									if cb.Num == 1 && cb.WireType == WireBytes {
										if ch, ok := parseObjectChange(streamID, cb.Bytes); ok {
											out = append(out, ch)
											matched = true
										}
									}
								}
								if !matched {
									if ch, ok := parseObjectChange(streamID, w.Bytes); ok {
										out = append(out, ch)
									}
								}
							}
						case 3: // Checkpoint / Watermark (periodic sync point)
							// Healthy periodic checkpoint; keep the session alive and record as Punctual activity.
							hasWatchActivity = true
						case 4, 5: // error (4) or done (5) -> com.google.rpc.Status
							if w.WireType == WireBytes {
								sf, _ := ParseFields(w.Bytes)
								var code uint64
								var msg string
								for _, s := range sf {
									if s.Num == 1 && s.WireType == WireVarint {
										code = s.Varint
									} else if s.Num == 2 && s.WireType == WireBytes {
										msg = string(s.Bytes)
									}
								}
								if debugWireEnabled() {
									fmt.Fprintf(os.Stderr, "[punctual] stream status response (stream=%d, field=%d, code=%d, msg=%s)\n", streamID, w.Num, code, msg)
								}
								if streamID == 1 || streamID == 2 || streamID == 5 || streamID == 7 {
									needsReconnect = true
								}
							}
						}
					}
				}
			}
		}
	}
	return out, hasWatchActivity, needsReconnect, nil
}
