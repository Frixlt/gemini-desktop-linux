package punctual

import (
	"bufio"
	"context"
	"encoding/base64"
	"encoding/json"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"io"
	"math/rand"
	"os"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"time"
)

func (w *Watcher) consumeBackChannel(handlerCtx context.Context, body io.ReadCloser, lastAID int, lastPunctualNano *atomic.Int64, handler Handler) (int, error) {
	reader := bufio.NewReaderSize(body, 64*1024)
	aid := lastAID

	if lastPunctualNano == nil {
		lastPunctualNano = &atomic.Int64{}
	}
	if lastPunctualNano.Load() == 0 {
		lastPunctualNano.Store(time.Now().UnixNano())
	}

	readTimeout := w.effectiveReadTimeout()
	punctualTimeout := w.effectivePunctualTimeout()

	elapsed := time.Since(time.Unix(0, lastPunctualNano.Load()))
	initialPunctualWait := punctualTimeout - elapsed
	if elapsed < 0 {
		initialPunctualWait = punctualTimeout
	} else if initialPunctualWait <= 0 {
		initialPunctualWait = time.Millisecond
	}

	// Monitor transport-layer read watchdog (including ["noop"]) separately from the Punctual activity frame watchdog (WatchStart/ChangeBatch/Checkpoint).
	doneCh := make(chan struct{})
	defer close(doneCh)
	readActivityCh := make(chan struct{}, 1)
	punctualActivityCh := make(chan struct{}, 1)

	var watchdogMu sync.Mutex
	var watchdogErr error
	setWatchdogErr := func(err error) {
		watchdogMu.Lock()
		if watchdogErr == nil {
			watchdogErr = err
		}
		watchdogMu.Unlock()
	}

	resetTimer := func(t *time.Timer, d time.Duration) {
		if !t.Stop() {
			select {
			case <-t.C:
			default:
			}
		}
		t.Reset(d)
	}

	go func() {
		readTimer := time.NewTimer(readTimeout)
		punctualTimer := time.NewTimer(initialPunctualWait)
		defer readTimer.Stop()
		defer punctualTimer.Stop()
		for {
			select {
			case <-doneCh:
				return
			case <-readActivityCh:
				resetTimer(readTimer, readTimeout)
			case <-punctualActivityCh:
				resetTimer(punctualTimer, punctualTimeout)
			case <-readTimer.C:
				fmt.Printf("[punctual] BackChannel %v read timeout detected -> forcing stream reconnect\n", readTimeout)
				setWatchdogErr(fmt.Errorf("BackChannel %v read timeout (zombie connection)", readTimeout))
				_ = body.Close()
				return
			case <-punctualTimer.C:
				fmt.Printf("[punctual] Punctual subscription silent for %v (zombie subscription) -> resubscribing with new session\n", punctualTimeout)
				setWatchdogErr(fmt.Errorf("Punctual subscription silent for %v (zombie subscription)", punctualTimeout))
				_ = body.Close()
				return
			}
		}
	}()

	touchRead := func() {
		select {
		case readActivityCh <- struct{}{}:
		default:
		}
	}
	touchPunctual := func() {
		select {
		case punctualActivityCh <- struct{}{}:
		default:
		}
	}

	for {
		// WebChannel chunks arrive as "<length>\n<JSON payload>" or newline-delimited JSON arrays.
		line, err := readBoundedLine(reader, maxWebChannelChunkBytes)
		if err != nil {
			watchdogMu.Lock()
			wErr := watchdogErr
			watchdogMu.Unlock()
			if wErr != nil {
				return aid, wErr
			}
			return aid, err
		}
		touchRead()
		trimmed := strings.TrimSpace(line)
		if trimmed == "" {
			continue
		}

		var chunk string
		if length, lerr := strconv.Atoi(trimmed); lerr == nil && length > 0 {
			if length > maxWebChannelChunkBytes {
				return aid, fmt.Errorf("WebChannel chunk size exceeded: %d bytes", length)
			}
			buf := make([]byte, length)
			if _, rerr := io.ReadFull(reader, buf); rerr != nil {
				watchdogMu.Lock()
				wErr := watchdogErr
				watchdogMu.Unlock()
				if wErr != nil {
					return aid, wErr
				}
				return aid, rerr
			}
			touchRead()
			chunk = string(buf)
		} else if strings.HasPrefix(trimmed, "[") {
			chunk = trimmed
		} else {
			continue
		}

		newAID, payloads, shouldStop := ParseWebChannelChunk(chunk)
		if newAID > aid {
			aid = newAID
		}
		reconnectNeeded := shouldStop
		for _, p := range payloads {
			changes, hasWatchActivity, needsReconnect, err := proto.DecodeMultiWatchResponseBatchWithActivity(p)
			if hasWatchActivity {
				lastPunctualNano.Store(time.Now().UnixNano())
				touchPunctual()
			}
			if needsReconnect {
				reconnectNeeded = true
			}
			if err != nil {
				continue
			}
			for _, ch := range changes {
				if os.Getenv("GEMINI_DEBUG_WIRE") == "1" {
					fmt.Printf("[punctual] Event received (stream=%d, path=%s, len=%d, hex=%x)\n", ch.StreamID, ch.ObjectPath, len(ch.Payload), ch.Payload)
				}
				ev, err := proto.DecodeWakeUpPayload(ch.StreamID, ch.ObjectPath, ch.Payload)
				if err != nil || ev == nil {
					if err != nil {
						fmt.Printf("[punctual] Event note: %v\n", err)
					}
					continue
				}
				if ev.RefreshDeviceStatus && ev.SessionRoutingKey == "" {
					fmt.Printf("[punctual] Device state refresh signal received (remote_enabled=%v)\n", ev.RefreshRemoteEnabled)
				} else if ev.IsClientSyncHint {
					fmt.Printf("[punctual] Conversation refresh hint detected (routing_key=%s)\n", ev.SessionRoutingKey)
				} else {
					fmt.Printf("[punctual] Remote execution trigger confirmed (routing_key=%s, task=%s)\n", ev.SessionRoutingKey, ev.ScheduledTaskName)
				}
				if ev.TargetDeviceID != "" && !strings.EqualFold(ev.TargetDeviceID, w.deviceID) {
					continue
				}
				go handler(handlerCtx, ev)
			}
		}
		if reconnectNeeded {
			return aid, fmt.Errorf("server closed stream or requested resync; resubscribing session")
		}
	}
}

func readBoundedLine(r *bufio.Reader, maxBytes int) (string, error) {
	var buf []byte
	for {
		frag, err := r.ReadSlice('\n')
		if len(buf)+len(frag) > maxBytes {
			return "", fmt.Errorf("WebChannel line size exceeded: %d bytes", maxBytes)
		}
		if err == nil {
			if len(buf) == 0 {
				return string(frag), nil
			}
			buf = append(buf, frag...)
			return string(buf), nil
		}
		if err == bufio.ErrBufferFull {
			buf = append(buf, frag...)
			continue
		}
		if len(buf) > 0 || len(frag) > 0 {
			buf = append(buf, frag...)
			return string(buf), err
		}
		return "", err
	}
}

// ParseWebChannelChunk extracts the last AID, decoded Protobuf byte slices, and stop-control flag from a WebChannel JSON array chunk.
func ParseWebChannelChunk(chunk string) (int, [][]byte, bool) {
	var outer []any
	if err := json.Unmarshal([]byte(chunk), &outer); err != nil {
		return 0, nil, false
	}
	maxAID := 0
	var out [][]byte
	shouldStop := false

	for _, elem := range outer {
		pair, ok := elem.([]any)
		if !ok || len(pair) < 2 {
			continue
		}
		if f, ok := pair[0].(float64); ok && int(f) > maxAID {
			maxAID = int(f)
		}
		inner, ok := pair[1].([]any)
		if !ok || len(inner) == 0 {
			continue
		}
		if tag, ok := inner[0].(string); ok && (tag == "stop" || tag == "close") {
			shouldStop = true
			continue
		}
		for _, item := range inner {
			switch val := item.(type) {
			case string:
				if val == "noop" || val == "c" {
					continue
				}
				if decoded, err := base64.StdEncoding.DecodeString(val); err == nil && len(decoded) > 0 {
					out = append(out, decoded)
				}
			case map[string]any:
				if raw, ok := val["__data__"].(string); ok {
					if decoded, err := base64.StdEncoding.DecodeString(raw); err == nil && len(decoded) > 0 {
						out = append(out, decoded)
					}
				}
			}
		}
	}
	return maxAID, out, shouldStop
}

func extractSID(body string) string {
	var outer []any
	for _, line := range strings.Split(body, "\n") {
		line = strings.TrimSpace(line)
		if !strings.HasPrefix(line, "[") {
			continue
		}
		if err := json.Unmarshal([]byte(line), &outer); err != nil {
			continue
		}
		for _, elem := range outer {
			pair, ok := elem.([]any)
			if !ok || len(pair) < 2 {
				continue
			}
			inner, ok := pair[1].([]any)
			if !ok || len(inner) < 2 {
				continue
			}
			if tag, ok := inner[0].(string); ok && tag == "c" {
				if sid, ok := inner[1].(string); ok {
					return sid
				}
			}
		}
	}
	return ""
}

func randomZX() string {
	const chars = "abcdefghijklmnopqrstuvwxyz0123456789"
	b := make([]byte, 12)
	for i := range b {
		b[i] = chars[rand.Intn(len(chars))]
	}
	return string(b)
}
