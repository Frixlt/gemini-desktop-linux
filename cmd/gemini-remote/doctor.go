package main

import (
	"context"
	"encoding/json"
	"fmt"
	"net"
	"net/http"
	"os"
	"strings"
	"time"

	"github.com/sam/gemini-remote-linux/internal/auth"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/punctual"
	"github.com/sam/gemini-remote-linux/internal/robin"
)

type doctorStatus string

const (
	doctorPass doctorStatus = "PASS"
	doctorWarn doctorStatus = "WARN"
	doctorFail doctorStatus = "FAIL"
)

type doctorCheck struct {
	Name      string       `json:"name"`
	Status    doctorStatus `json:"status"`
	LatencyMs int64        `json:"latency_ms"`
	Detail    string       `json:"detail"`
	Hint      string       `json:"hint,omitempty"`
}

type doctorReport struct {
	OK     bool          `json:"ok"`
	Checks []doctorCheck `json:"checks"`
}

// diagnoseErrorHint classifies the most likely cause and a first remediation hint from gRPC/HTTP error text.
func diagnoseErrorHint(checkName string, err error) string {
	if err == nil {
		return ""
	}
	low := strings.ToLower(err.Error())
	switch {
	case strings.Contains(low, "unauthenticated") ||
		strings.Contains(low, "401") ||
		strings.Contains(low, "invalid_grant") ||
		strings.Contains(low, "token"):
		return "OAuth token is likely expired or missing. Please run 'gemini-remote login' again."
	case strings.Contains(low, "invalid_argument") ||
		strings.Contains(low, "clienttype") ||
		strings.Contains(low, "400"):
		return "Server RequestMetadata or app_version requirements may have changed. See docs/UPSTREAM_SYNC.md."
	case strings.Contains(low, "unimplemented") || strings.Contains(low, "404"):
		return "Remote RPC path or endpoint may have changed. A protocol Diff against a newer app version is needed."
	case strings.Contains(low, "permission_denied") || strings.Contains(low, "403"):
		return "Missing OAuth scope or restricted account permissions suspected. Run 'gemini-remote login' to re-consent scopes."
	case strings.Contains(low, "deadline") || strings.Contains(low, "timeout") || strings.Contains(low, "no such host"):
		return "Please check your network connection or proxy settings."
	default:
		if checkName == "punctual_choose_server" {
			return "Check whether the Signaler endpoint/headers changed using GEMINI_DEBUG_WIRE=1."
		}
		return "Retry with GEMINI_DEBUG_WIRE=1 for detailed wire inspection."
	}
}

func runDoctorCheck(ctx context.Context, name string, fn func(context.Context) (doctorStatus, string, string)) doctorCheck {
	t0 := time.Now()
	if ctx == nil {
		ctx = context.Background()
	}
	checkCtx, cancel := context.WithTimeout(ctx, 15*time.Second)
	defer cancel()
	status, detail, hint := fn(checkCtx)
	return doctorCheck{
		Name:      name,
		Status:    status,
		LatencyMs: time.Since(t0).Milliseconds(),
		Detail:    detail,
		Hint:      hint,
	}
}

func checkConfigAndCredentials(cfg *config.Config) (doctorStatus, string, string) {
	if strings.TrimSpace(cfg.DeviceID) == "" {
		return doctorFail, "Device identifier is empty.", "Check or reinitialize the config file."
	}
	hasCreds := strings.TrimSpace(cfg.OAuthClientID) != "" && strings.TrimSpace(cfg.OAuthClientSecret) != ""
	if !hasCreds {
		return doctorWarn,
			fmt.Sprintf("Config loaded (%d connected folders, no custom OAuth keys set — using built-in defaults)", len(cfg.ConnectedFolders)),
			"If needed, run 'gemini-remote extract-keys <Gemini.app>' to refresh credentials."
	}
	return doctorPass, fmt.Sprintf("Config and OAuth credentials OK (%d connected folders)", len(cfg.ConnectedFolders)), ""
}

func handleDoctor(ctx context.Context, cfg *config.Config, authMgr *auth.Manager, args []string) {
	jsonMode := false
	for _, a := range args {
		if a == "--json" {
			jsonMode = true
		}
	}

	checks := make([]doctorCheck, 0, 7)
	robinCli := robin.NewClient(cfg, authMgr, nil, nil)

	// 1. Check config and OAuth credentials
	checks = append(checks, runDoctorCheck(ctx, "config_and_credentials", func(_ context.Context) (doctorStatus, string, string) {
		return checkConfigAndCredentials(cfg)
	}))

	// 2. Check OAuth token validity and refresh
	tokenOK := false
	if ctx.Err() == nil {
		checks = append(checks, runDoctorCheck(ctx, "oauth_token", func(c context.Context) (doctorStatus, string, string) {
			tok, err := authMgr.AccessToken(c)
			if err != nil {
				return doctorFail, fmt.Sprintf("Failed to obtain token: %v", err), diagnoseErrorHint("oauth_token", err)
			}
			if strings.TrimSpace(tok) == "" {
				return doctorFail, "Empty access token returned", "Please run 'gemini-remote login' again."
			}
			tokenOK = true
			return doctorPass, "Access token valid (refresh verified)", ""
		}))
	}

	if tokenOK && ctx.Err() == nil {
		// 3. Robin GetUserStatus (verify model/version compatibility)
		checks = append(checks, runDoctorCheck(ctx, "robin_user_status", func(c context.Context) (doctorStatus, string, string) {
			res, err := robinCli.GetUserStatus(c)
			if err != nil {
				return doctorFail, fmt.Sprintf("GetUserStatus failed: %v", err), diagnoseErrorHint("robin_user_status", err)
			}
			pickerCnt := 0
			for _, m := range res.Models {
				if m.InPicker {
					pickerCnt++
				}
			}
			if len(res.Models) == 0 {
				return doctorWarn, "Request succeeded but model list is empty (possible schema change)", "Inspect GetUserStatus response fields with GEMINI_DEBUG_WIRE=1."
			}
			return doctorPass, fmt.Sprintf("OK (%d models, %d shown in picker)", len(res.Models), pickerCnt), ""
		}))

		// 4. Robin ListConversations (read-only 1-item fetch)
		if ctx.Err() == nil {
			checks = append(checks, runDoctorCheck(ctx, "robin_conversations", func(c context.Context) (doctorStatus, string, string) {
				res, err := robinCli.ListConversations(c, 1, "")
				if err != nil {
					return doctorFail, fmt.Sprintf("ListConversations failed: %v", err), diagnoseErrorHint("robin_conversations", err)
				}
				return doctorPass, fmt.Sprintf("OK (%d sample conversation(s) fetched)", len(res.Conversations)), ""
			}))
		}

		// 5. GeminiNotifyService ListDevices (verify remote device registration)
		if ctx.Err() == nil {
			checks = append(checks, runDoctorCheck(ctx, "robin_devices", func(c context.Context) (doctorStatus, string, string) {
				devs, err := robinCli.ListDevices(c)
				if err != nil {
					return doctorFail, fmt.Sprintf("ListDevices failed: %v", err), diagnoseErrorHint("robin_devices", err)
				}
				registeredSelf := false
				for _, dev := range devs {
					if strings.EqualFold(dev.DeviceID, cfg.DeviceID) {
						registeredSelf = true
						break
					}
				}
				if !registeredSelf {
					return doctorWarn,
						fmt.Sprintf("Current PC is not among %d registered device(s)", len(devs)),
						"Run 'gemini-remote register' to control this PC remotely from your phone."
				}
				return doctorPass, fmt.Sprintf("OK (%d registered device(s), current PC confirmed)", len(devs)), ""
			}))
		}

		// 6. Verify Punctual chooseServer endpoint
		if ctx.Err() == nil {
			checks = append(checks, runDoctorCheck(ctx, "punctual_choose_server", func(c context.Context) (doctorStatus, string, string) {
				w := punctual.NewWatcher(authMgr, cfg.DeviceID)
				if err := w.ProbeServer(c); err != nil {
					return doctorFail, fmt.Sprintf("chooseServer failed: %v", err), diagnoseErrorHint("punctual_choose_server", err)
				}
				return doctorPass, "Signaler Punctual server session negotiation OK", ""
			}))
		}
	}

	// 7. Local daemon Unix socket health check (WARN if not running)
	if ctx.Err() == nil {
		checks = append(checks, runDoctorCheck(ctx, "local_daemon_socket", func(c context.Context) (doctorStatus, string, string) {
			sockPath, err := config.SocketPath()
			if err != nil || sockPath == "" {
				return doctorWarn, "Could not determine socket path.", ""
			}
			if _, err := os.Stat(sockPath); err != nil {
				return doctorWarn, "Local daemon socket not found (daemon stopped)", "Run 'systemctl --user start gemini-remote.service' to use background remote sync and GUI."
			}
			cli := &http.Client{
				Timeout: 3 * time.Second,
				Transport: &http.Transport{
					DialContext: func(dctx context.Context, _, _ string) (net.Conn, error) {
						var d net.Dialer
						return d.DialContext(dctx, "unix", sockPath)
					},
				},
			}
			req, err := http.NewRequestWithContext(c, http.MethodGet, "http://unix/health", nil)
			if err != nil {
				return doctorFail, fmt.Sprintf("Failed to create request: %v", err), ""
			}
			resp, err := cli.Do(req)
			if err != nil {
				return doctorWarn, fmt.Sprintf("Socket file exists but is not responding: %v", err), "Restart the daemon: systemctl --user restart gemini-remote.service"
			}
			defer resp.Body.Close()
			var payload struct {
				OK bool `json:"ok"`
			}
			if err := json.NewDecoder(resp.Body).Decode(&payload); err != nil || !payload.OK {
				return doctorFail, fmt.Sprintf("Abnormal /health response (HTTP %d)", resp.StatusCode), "Check daemon logs: journalctl --user -u gemini-remote"
			}
			return doctorPass, "Local IPC socket (/health) OK", ""
		}))
	}

	allOK := ctx.Err() == nil
	for _, ch := range checks {
		if ch.Status == doctorFail {
			allOK = false
			break
		}
	}

	report := doctorReport{
		OK:     allOK,
		Checks: checks,
	}

	if jsonMode {
		enc, _ := json.MarshalIndent(report, "", "  ")
		fmt.Println(string(enc))
	} else {
		fmt.Println("gemini-remote protocol & connectivity self-check")
		fmt.Println("----------------------------------------")
		for _, ch := range checks {
			fmt.Printf("[%s] %-24s (%4dms) %s\n", ch.Status, ch.Name, ch.LatencyMs, ch.Detail)
			if ch.Hint != "" {
				fmt.Printf("       ↳ Hint: %s\n", ch.Hint)
			}
		}
		fmt.Println("----------------------------------------")
		if allOK {
			fmt.Println("Result: core protocol and authentication checks passed")
		} else {
			fmt.Println("Result: failures detected. See the hints above and docs/UPSTREAM_SYNC.md.")
		}
	}

	if !allOK {
		os.Exit(1)
	}
}
