package robin

import (
	"context"
	"fmt"
	"io"
	"time"
)

func (c *Client) streamActiveTurnRolloverGrace() time.Duration {
	if c.activeTurnRolloverGrace > 0 {
		return c.activeTurnRolloverGrace
	}
	return defaultActiveTurnRolloverGrace
}

func (c *Client) streamGracefulCloseTimeout() time.Duration {
	if c.gracefulCloseTimeout > 0 {
		return c.gracefulCloseTimeout
	}
	return defaultGracefulCloseTimeout
}

func (c *Client) streamGracefulReconnectDelay() time.Duration {
	if c.gracefulReconnectDelay > 0 {
		return c.gracefulReconnectDelay
	}
	return defaultGracefulReconnectDelay
}

func (c *Client) streamForcedReconnectDelay() time.Duration {
	if c.forcedReconnectDelay > 0 {
		return c.forcedReconnectDelay
	}
	return defaultForcedReconnectDelay
}

func (c *Client) streamShortStreamThreshold() time.Duration {
	if c.shortStreamThreshold > 0 {
		return c.shortStreamThreshold
	}
	return defaultShortStreamThreshold
}

func (c *Client) streamProactiveRetryBaseDelay() time.Duration {
	if c.proactiveRetryBaseDelay > 0 {
		return c.proactiveRetryBaseDelay
	}
	return defaultProactiveRetryBaseDelay
}

func (c *Client) remoteToolsURL() string {
	if c.remoteToolEndpoint != "" {
		return c.remoteToolEndpoint
	}
	return "https://" + DefaultHost + PathExecuteTools
}

func (c *Client) getAccessToken(ctx context.Context) (string, error) {
	if c.accessTokenFn != nil {
		return c.accessTokenFn(ctx)
	}
	return c.authMgr.AccessToken(ctx)
}

// ExecuteRemoteToolsSessionWithHooks runs the bidirectional gRPC remote tool session with state-tracking hooks.
func (c *Client) ExecuteRemoteToolsSessionWithHooks(ctx context.Context, sessionRoutingKey, routingToken string, hooks SessionHooks) error {
	const (
		maxErrorRetries            = 5
		maxProactiveConnectRetries = 5
		maxIdleRenewals            = 15 // Max idle stream renewals (~60 min; afterwards re-enter via ClientSync hint or WakeUp)
	)
	errorAttempt := 0
	proactiveAttempt := 0
	idleRenewals := 0
	everHadHealthy := false
	everHadToolCalls := false
	currentToken := routingToken

	for {
		if ctx.Err() != nil {
			return ctx.Err()
		}

		res := c.runSingleRemoteToolStream(ctx, sessionRoutingKey, currentToken, hooks)
		if ctx.Err() != nil {
			return nil
		}
		if res.hadHealthyActivity {
			everHadHealthy = true
		}
		if res.hadToolCalls {
			everHadToolCalls = true
			idleRenewals = 0
		}

		switch res.outcome {
		case streamNoActiveSession:
			if hooks.Proactive && !everHadHealthy && !everHadToolCalls && proactiveAttempt < maxProactiveConnectRetries {
				shift := proactiveAttempt
				if shift > 3 {
					shift = 3
				}
				waitDelay := c.streamProactiveRetryBaseDelay() << shift
				proactiveAttempt++
				fmt.Printf("[robin] Proactive local session not yet registered -> retrying in %v (%d/%d, routing_key=%s)\n",
					waitDelay, proactiveAttempt, maxProactiveConnectRetries, sessionRoutingKey)
				select {
				case <-ctx.Done():
					return nil
				case <-time.After(waitDelay):
				}
				continue
			}
			fmt.Printf("[robin] Server active session ended -> exiting session loop (routing_key=%s)\n", sessionRoutingKey)
			return nil
		case streamRenewAcrossTurns:
			errorAttempt = 0
			proactiveAttempt = 0
			if !res.hadToolCalls && !res.fromHintRefresh {
				idleRenewals++
				if idleRenewals > maxIdleRenewals {
					fmt.Printf("[robin] Prolonged idle session wait ended -> waiting for next signal (routing_key=%s)\n", sessionRoutingKey)
					return nil
				}
			}
			if hooks.OnIdle != nil {
				hooks.OnIdle(true)
			}
			// Ensure enough reconnect delay when the server did not close with a graceful EOF or short-lived streams end repeatedly,
			// preventing races between server-side cleanup (unregister) of the previous stream and registration of the new one.
			waitDelay := c.streamGracefulReconnectDelay()
			if !res.gracefulEOF || res.duration < c.streamShortStreamThreshold() {
				if forced := c.streamForcedReconnectDelay(); forced > waitDelay {
					waitDelay = forced
				}
			}
			fmt.Printf("[robin] Waiting to reconnect stream to preserve multi-turn session (routing_key=%s, idle=%d/%d, graceful_eof=%v, wait=%v)\n",
				sessionRoutingKey, idleRenewals, maxIdleRenewals, res.gracefulEOF, waitDelay)
			select {
			case <-ctx.Done():
				return nil
			case <-time.After(waitDelay):
			}
			continue
		default:
			if res.grpcStatus == "5" { // NOT_FOUND: server session expired or not yet registered after proactive connect
				if hooks.Proactive && !everHadHealthy && !everHadToolCalls && proactiveAttempt < maxProactiveConnectRetries {
					shift := proactiveAttempt
					if shift > 3 {
						shift = 3
					}
					waitDelay := c.streamProactiveRetryBaseDelay() << shift
					proactiveAttempt++
					fmt.Printf("[robin] Proactive local session NOT_FOUND -> retrying in %v (%d/%d, routing_key=%s)\n",
						waitDelay, proactiveAttempt, maxProactiveConnectRetries, sessionRoutingKey)
					select {
					case <-ctx.Done():
						return nil
					case <-time.After(waitDelay):
					}
					continue
				}
				fmt.Printf("[robin] Server session expired (NOT_FOUND) -> exiting session loop (routing_key=%s)\n", sessionRoutingKey)
				return nil
			}
			if res.grpcStatus == "8" && currentToken != "" { // RESOURCE_EXHAUSTED: drop routing_token and retry
				fmt.Printf("[robin] Received RESOURCE_EXHAUSTED -> reconnecting without routing_token (routing_key=%s)\n", sessionRoutingKey)
				currentToken = ""
			}
			errorAttempt++
			if errorAttempt > maxErrorRetries {
				return fmt.Errorf("exceeded max reconnect attempts (%d) (last error: %w)", maxErrorRetries, res.err)
			}
			if c.h2Client != nil {
				c.h2Client.CloseIdleConnections()
			}
			backoff := time.Duration(800*(1<<(errorAttempt-1))) * time.Millisecond
			if backoff > 8*time.Second {
				backoff = 8 * time.Second
			}
			fmt.Printf("[robin] Stream error (%v), retrying in %v (%d/%d)\n", res.err, backoff, errorAttempt, maxErrorRetries)
			select {
			case <-ctx.Done():
				return nil
			case <-time.After(backoff):
			}
		}
	}
}

type streamOutcome int

const (
	streamError streamOutcome = iota
	streamRenewAcrossTurns
	streamNoActiveSession
)

type streamResult struct {
	outcome            streamOutcome
	hadHealthyActivity bool
	hadToolCalls       bool
	grpcStatus         string
	gracefulEOF        bool
	fromHintRefresh    bool
	duration           time.Duration
	err                error
}

// drainResponseUntilEOF waits up to timeout for the server to close the response stream with a clean EOF
// after a client half-close. Returns true if the server closed cleanly, false if forcibly closed on timeout.
func drainResponseUntilEOF(body io.ReadCloser, timeout time.Duration, forceClose func()) bool {
	t := time.AfterFunc(timeout, forceClose)
	defer t.Stop()
	const chunkLimit = 256 * 1024
	var total int64
	for total < maxDrainEOFBytes {
		remaining := maxDrainEOFBytes - total
		if remaining > chunkLimit {
			remaining = chunkLimit
		}
		n, err := io.Copy(io.Discard, io.LimitReader(body, remaining))
		if err != nil {
			return false
		}
		total += n
		if n < remaining {
			return true
		}
	}
	var b [1]byte
	_, err := body.Read(b[:])
	return err == io.EOF
}
