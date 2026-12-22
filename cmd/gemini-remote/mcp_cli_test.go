package main

import (
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"testing"

	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/tools"
)

func TestApplyMCPSetArgs(t *testing.T) {
	cfg := &config.Config{
		DeviceID:   "dev-local",
		DeviceName: "linux-box",
	}

	changed, setModel, err := applyMCPSetArgs(cfg, []string{
		"--model", "gemini-3-pro",
		"--thinking=high",
		"--device", "dev-other",
		"--agent-task", "false",
		"--temporary=true",
	})
	if err != nil {
		t.Fatalf("applyMCPSetArgs failed: %v", err)
	}
	if !changed || setModel != "gemini-3-pro" {
		t.Fatalf("expected changed=true, setModel=gemini-3-pro, got=%v, %q", changed, setModel)
	}

	b := cfg.GetMCPBridge()
	if b.DefaultModel != "gemini-3-pro" || b.DefaultThinkingLevel != "high" || b.DefaultDeviceID != "dev-other" {
		t.Fatalf("config values mismatch: %+v", b)
	}
	if b.EffectiveAgentTask() {
		t.Fatal("expected agent_task to be false")
	}
	if !b.DefaultTemporary {
		t.Fatal("expected temporary to be true")
	}

	// Verify auto / local / reset behavior
	_, _, err = applyMCPSetArgs(cfg, []string{"--model", "auto", "--thinking", "auto", "--device", "local"})
	if err != nil {
		t.Fatalf("auto/local clear failed: %v", err)
	}
	b = cfg.GetMCPBridge()
	if b.DefaultModel != "" || b.DefaultThinkingLevel != "" || b.DefaultDeviceID != "" {
		t.Fatalf("auto/local clear failed: %+v", b)
	}

	_, _, err = applyMCPSetArgs(cfg, []string{"--reset"})
	if err != nil {
		t.Fatalf("reset failed: %v", err)
	}
	b = cfg.GetMCPBridge()
	if !b.EffectiveAgentTask() || b.DefaultTemporary {
		t.Fatalf("defaults mismatch after reset: %+v", b)
	}
}

func TestApplyMCPSetArgsValidation(t *testing.T) {
	cfg := &config.Config{}
	if _, _, err := applyMCPSetArgs(cfg, []string{"--thinking", "ultra"}); err == nil {
		t.Fatal("expected error for invalid thinking level")
	}
	if _, _, err := applyMCPSetArgs(cfg, []string{"--agent-task", "maybe"}); err == nil {
		t.Fatal("expected error for invalid bool value")
	}
}

func TestReadImportTokenArgAndStdin(t *testing.T) {
	tok, err := readImportToken([]string{"direct-tok"}, strings.NewReader("ignored"))
	if err != nil || tok != "direct-tok" {
		t.Fatalf("failed reading token from arg: tok=%q err=%v", tok, err)
	}
	tok, err = readImportToken([]string{"-"}, strings.NewReader("  stdin-dash-tok\n"))
	if err != nil || tok != "stdin-dash-tok" {
		t.Fatalf("failed reading token from '-' stdin: tok=%q err=%v", tok, err)
	}
	tok, err = readImportToken(nil, strings.NewReader("stdin-omit-tok\n"))
	if err != nil || tok != "stdin-omit-tok" {
		t.Fatalf("failed reading token from omitted-arg stdin: tok=%q err=%v", tok, err)
	}
	if _, err := readImportToken(nil, strings.NewReader("   \n")); err == nil {
		t.Fatal("empty stdin input should return an error")
	}
}

func TestConnectedFolderAddValidateAndRemove(t *testing.T) {
	fakeHome := t.TempDir()
	t.Setenv("HOME", fakeHome)

	dir := filepath.Join(fakeHome, "work")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		t.Fatalf("failed to create directory: %v", err)
	}
	regularFile := filepath.Join(fakeHome, "file.txt")
	if err := os.WriteFile(regularFile, []byte("hi"), 0o600); err != nil {
		t.Fatalf("failed to create file: %v", err)
	}

	cfg := &config.Config{}

	// Reject nonexistent paths and regular files
	if _, _, err := addConnectedFolder(cfg, filepath.Join(fakeHome, "missing")); err == nil {
		t.Fatal("nonexistent path should be rejected")
	}
	if _, _, err := addConnectedFolder(cfg, regularFile); err == nil {
		t.Fatal("regular file path should be rejected")
	}

	// Add with ~ expansion and detect duplicates
	abs, added, err := addConnectedFolder(cfg, "~/work")
	if err != nil || !added || abs != dir {
		t.Fatalf("failed adding folder with ~ expansion: abs=%q added=%v err=%v", abs, added, err)
	}
	if _, addedAgain, err := addConnectedFolder(cfg, dir); err != nil || addedAgain {
		t.Fatalf("adding duplicate folder should return added=false: added=%v err=%v", addedAgain, err)
	}

	// Removing nonexistent entry returns removed=false
	if _, removed := removeConnectedFolder(cfg, filepath.Join(fakeHome, "not-added")); removed {
		t.Fatal("removing unregistered folder should return removed=false")
	}
	if len(cfg.ConnectedFolders) != 1 {
		t.Fatalf("existing folder should be preserved: %v", cfg.ConnectedFolders)
	}

	// Removing registered entry succeeds
	if _, removed := removeConnectedFolder(cfg, "~/work"); !removed || len(cfg.ConnectedFolders) != 0 {
		t.Fatalf("failed removing folder: removed=%v folders=%v", removed, cfg.ConnectedFolders)
	}
}

func TestUsageTextMatchesActualToolsAndCommands(t *testing.T) {
	txt := usageText()
	wantCount := strconv.Itoa(len(tools.NewExecutor(nil, nil, nil, nil).Declarations()))
	for _, want := range []string{
		wantCount + " local tools",
		"local tool (" + wantCount + " total)",
		"mcp [show|set|models|usage]",
		"import-token [<token>|-]",
	} {
		if !strings.Contains(txt, want) {
			t.Fatalf("expected usageText to contain %q:\n%s", want, txt)
		}
	}
}

func TestStripProfileFlag(t *testing.T) {
	cases := []struct {
		name        string
		args        []string
		wantProfile string
		wantArgs    []string
		wantErr     bool
	}{
		{
			name:        "global --profile before subcommand",
			args:        []string{"--profile", "work", "status"},
			wantProfile: "work",
			wantArgs:    []string{"status"},
		},
		{
			name:        "global -p before ask prompt containing -p",
			args:        []string{"-p", "work", "ask", "explain -p foo"},
			wantProfile: "work",
			wantArgs:    []string{"ask", "explain -p foo"},
		},
		{
			name:        "post-subcommand --profile stops at positional prompt",
			args:        []string{"ask", "--profile", "work", "explain", "-p", "foo"},
			wantProfile: "work",
			wantArgs:    []string{"ask", "explain", "-p", "foo"},
		},
		{
			name:        "stops at double dash after subcommand",
			args:        []string{"ask", "--", "--profile", "foo"},
			wantProfile: "",
			wantArgs:    []string{"ask", "--", "--profile", "foo"},
		},
		{
			name:        "stops at double dash before subcommand",
			args:        []string{"--", "--profile", "foo"},
			wantProfile: "",
			wantArgs:    []string{"--", "--profile", "foo"},
		},
		{
			name:    "rejects empty --profile=",
			args:    []string{"--profile=", "status"},
			wantErr: true,
		},
		{
			name:    "rejects whitespace --profile=",
			args:    []string{"--profile=   ", "status"},
			wantErr: true,
		},
		{
			name:    "rejects empty --profile value",
			args:    []string{"--profile", "", "status"},
			wantErr: true,
		},
		{
			name:    "rejects trailing -p",
			args:    []string{"-p"},
			wantErr: true,
		},
	}

	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			gotArgs, gotProfile, err := stripProfileFlag(tc.args)
			if tc.wantErr {
				if err == nil {
					t.Fatalf("expected error for args=%v, got profile=%q out=%v", tc.args, gotProfile, gotArgs)
				}
				return
			}
			if err != nil {
				t.Fatalf("unexpected error for args=%v: %v", tc.args, err)
			}
			if gotProfile != tc.wantProfile {
				t.Fatalf("profile mismatch: got=%q want=%q", gotProfile, tc.wantProfile)
			}
			if len(gotArgs) != len(tc.wantArgs) {
				t.Fatalf("args length mismatch: got=%v want=%v", gotArgs, tc.wantArgs)
			}
			for i := range gotArgs {
				if gotArgs[i] != tc.wantArgs[i] {
					t.Fatalf("args[%d] mismatch: got=%v want=%v", i, gotArgs, tc.wantArgs)
				}
			}
		})
	}
}
