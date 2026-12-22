package main

import (
	"context"
	"errors"
	"strings"
	"testing"
	"time"

	"github.com/sam/gemini-remote-linux/internal/config"
)

func TestDiagnoseErrorHint(t *testing.T) {
	cases := []struct {
		name      string
		checkName string
		err       error
		wantSub   string
	}{
		{
			name:      "OAuth expired",
			checkName: "oauth_token",
			err:       errors.New("rpc error: code = Unauthenticated"),
			wantSub:   "gemini-remote login",
		},
		{
			name:      "metadata/version mismatch",
			checkName: "robin_user_status",
			err:       errors.New("INVALID_ARGUMENT: ClientType is UNSPECIFIED"),
			wantSub:   "UPSTREAM_SYNC.md",
		},
		{
			name:      "RPC unimplemented",
			checkName: "robin_conversations",
			err:       errors.New("gRPC status=12 UNIMPLEMENTED"),
			wantSub:   "Diff",
		},
		{
			name:      "Punctual default hint",
			checkName: "punctual_choose_server",
			err:       errors.New("unexpected wire EOF"),
			wantSub:   "GEMINI_DEBUG_WIRE=1",
		},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got := diagnoseErrorHint(tc.checkName, tc.err)
			if !strings.Contains(got, tc.wantSub) {
				t.Fatalf("expected hint to contain %q: got=%q", tc.wantSub, got)
			}
		})
	}
}

func TestRunDoctorCheckPropagatesParentContext(t *testing.T) {
	parentCtx, cancel := context.WithCancel(context.Background())
	go func() {
		time.Sleep(30 * time.Millisecond)
		cancel()
	}()

	start := time.Now()
	chk := runDoctorCheck(parentCtx, "cancel_test", func(c context.Context) (doctorStatus, string, string) {
		<-c.Done()
		return doctorFail, c.Err().Error(), ""
	})
	elapsed := time.Since(start)
	if elapsed > 1*time.Second {
		t.Fatalf("parent context cancellation should propagate immediately to runDoctorCheck: elapsed=%v", elapsed)
	}
	if chk.Status != doctorFail || !strings.Contains(chk.Detail, "context canceled") {
		t.Fatalf("unexpected cancellation result: %+v", chk)
	}
}

func TestCheckConfigAndCredentialsDoesNotMaskEmptyDeviceID(t *testing.T) {
	cases := []struct {
		name       string
		cfg        *config.Config
		wantStatus doctorStatus
		wantSub    string
	}{
		{
			name:       "empty DeviceID without creds fails",
			cfg:        &config.Config{},
			wantStatus: doctorFail,
			wantSub:    "Device identifier is empty",
		},
		{
			name: "empty DeviceID with creds fails",
			cfg: &config.Config{
				OAuthClientID:     "cid",
				OAuthClientSecret: "csec",
			},
			wantStatus: doctorFail,
			wantSub:    "Device identifier is empty",
		},
		{
			name:       "non-empty DeviceID without creds warns",
			cfg:        &config.Config{DeviceID: "dev-1"},
			wantStatus: doctorWarn,
			wantSub:    "no custom OAuth keys set",
		},
		{
			name: "non-empty DeviceID with creds passes",
			cfg: &config.Config{
				DeviceID:          "dev-1",
				OAuthClientID:     "cid",
				OAuthClientSecret: "csec",
			},
			wantStatus: doctorPass,
			wantSub:    "OK",
		},
	}

	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			status, detail, _ := checkConfigAndCredentials(tc.cfg)
			if status != tc.wantStatus {
				t.Fatalf("status mismatch: got=%s want=%s detail=%q", status, tc.wantStatus, detail)
			}
			if !strings.Contains(detail, tc.wantSub) {
				t.Fatalf("detail mismatch: got=%q want substring %q", detail, tc.wantSub)
			}
		})
	}
}
