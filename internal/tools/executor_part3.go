package tools

import (
	"context"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"syscall"
	"time"
)

func (e *Executor) runTrackedMCP(ctx context.Context, outerTool, srv, tool string, args map[string]any) (map[string]any, error) {
	acct, conv := TaskScopeFromContext(ctx)
	callLabel := tool
	if srv != "" && tool != "" {
		callLabel = srv + "." + tool
	} else if callLabel == "" {
		callLabel = outerTool
	}
	var taskInfo TaskInfo
	if e.tasks != nil {
		title := strArg(args, "explanation", "intent")
		taskInfo = e.tasks.StartTask(acct, conv, title, callLabel, outerTool, nil)
	}
	r, err := e.mcpReg.Execute(ctx, srv, tool, args)
	if e.tasks != nil && taskInfo.ID != "" {
		if err != nil {
			e.tasks.AppendLine(taskInfo.ID, "error: "+err.Error())
			e.tasks.FinishTask(taskInfo.ID, "failed", 1)
		} else {
			e.tasks.AppendLine(taskInfo.ID, "completed: "+callLabel)
			e.tasks.FinishTask(taskInfo.ID, "done", 0)
		}
	}
	return r, err
}

func envWithWorkspaceDir(base []string, wsDir string) []string {
	if wsDir == "" {
		return base
	}
	out := make([]string, 0, len(base)+1)
	for _, kv := range base {
		if strings.HasPrefix(kv, "GEMINI_WORKSPACE_DIR=") {
			continue
		}
		out = append(out, kv)
	}
	out = append(out, "GEMINI_WORKSPACE_DIR="+wsDir)
	return out
}

func (e *Executor) scopeWorkspaceDir(ctx context.Context) (string, error) {
	if e.goals == nil {
		return "", nil
	}
	acct, conv := TaskScopeFromContext(ctx)
	return e.goals.EnsureWorkspaceDir(acct, conv)
}

func (e *Executor) toolRunCommand(ctx context.Context, args map[string]any) (map[string]any, error) {
	cmdStr := strArg(args, "command", "CommandLine")
	if cmdStr == "" {
		return nil, fmt.Errorf("command parameter is empty")
	}
	wd := e.defaultWorkDir(args)
	wsDir, _ := e.scopeWorkspaceDir(ctx)
	timeoutMs := intArg(args, 60000, "timeout_ms", "WaitMsBeforeAsync")
	if timeoutMs <= 0 {
		timeoutMs = 60000
	}
	if timeoutMs > 300000 {
		timeoutMs = 300000
	}

	e.procMu.Lock()
	e.pruneExitedProcsLocked()
	if e.runningProcsLocked()+e.startingProcs >= maxRunningProcs {
		e.procMu.Unlock()
		return nil, fmt.Errorf("maximum number of concurrent background commands (%d) reached", maxRunningProcs)
	}
	e.startingProcs++
	e.procMu.Unlock()

	cmd := exec.Command("bash", "-c", cmdStr)
	cmd.Dir = wd
	if wsDir != "" {
		cmd.Env = envWithWorkspaceDir(os.Environ(), wsDir)
	}
	cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
	stdin, err := cmd.StdinPipe()
	if err != nil {
		e.procMu.Lock()
		e.startingProcs--
		e.procMu.Unlock()
		return nil, err
	}

	proc := &bgProcess{
		id:     newShortID(),
		cmd:    cmd,
		stdin:  stdin,
		stdout: newCappedBuffer(maxBgOutputBytes),
		stderr: newCappedBuffer(maxBgOutputBytes),
		done:   make(chan struct{}),
	}

	var taskInfo TaskInfo
	var taskOutW, taskErrW *TaskOutputWriter
	if e.tasks != nil {
		acct, conv := TaskScopeFromContext(ctx)
		title := strArg(args, "explanation", "intent")
		taskInfo = e.tasks.StartTask(acct, conv, title, cmdStr, "run_command", func() {
			proc.mu.Lock()
			if !proc.exited {
				killProcessGroup(proc.cmd)
			}
			proc.mu.Unlock()
		})
		taskOutW = e.tasks.NewOutputWriter(taskInfo.ID)
		taskErrW = e.tasks.NewOutputWriter(taskInfo.ID)
		cmd.Stdout = io.MultiWriter(proc.stdout, taskOutW)
		cmd.Stderr = io.MultiWriter(proc.stderr, taskErrW)
	} else {
		cmd.Stdout = proc.stdout
		cmd.Stderr = proc.stderr
	}

	if err := cmd.Start(); err != nil {
		e.procMu.Lock()
		e.startingProcs--
		e.procMu.Unlock()
		_ = stdin.Close()
		if e.tasks != nil && taskInfo.ID != "" {
			e.tasks.AppendLine(taskInfo.ID, "error: "+err.Error())
			e.tasks.FinishTask(taskInfo.ID, "failed", 1)
		}
		return nil, err
	}

	e.procMu.Lock()
	e.startingProcs--
	e.pruneExitedProcsLocked()
	e.procs[proc.id] = proc
	e.procMu.Unlock()

	go func() {
		_ = waitForProcessExitNoReap(cmd)
		proc.mu.Lock()
		proc.exited = true
		proc.mu.Unlock()

		err := cmd.Wait()
		proc.mu.Lock()
		proc.exited = true
		proc.finishedAt = time.Now()
		if proc.stdin != nil {
			_ = proc.stdin.Close()
			proc.stdin = nil
		}
		if err != nil {
			if ee, ok := err.(*exec.ExitError); ok {
				proc.exitCode = ee.ExitCode()
			} else {
				proc.exitCode = 1
			}
		}
		exitCode := proc.exitCode
		proc.mu.Unlock()
		if taskOutW != nil {
			taskOutW.Flush()
		}
		if taskErrW != nil {
			taskErrW.Flush()
		}
		if e.tasks != nil && taskInfo.ID != "" {
			status := "done"
			if exitCode != 0 {
				status = "failed"
			}
			e.tasks.FinishTask(taskInfo.ID, status, exitCode)
		}
		close(proc.done)
	}()

	timer := time.NewTimer(time.Duration(timeoutMs) * time.Millisecond)
	defer timer.Stop()

	select {
	case <-proc.done:
		proc.mu.Lock()
		exitCode := proc.exitCode
		proc.mu.Unlock()
		return map[string]any{
			"status":    "completed",
			"exit_code": exitCode,
			"stdout":    truncateStr(proc.stdout.String(), 64000),
			"stderr":    truncateStr(proc.stderr.String(), 64000),
		}, nil
	case <-ctx.Done():
		proc.mu.Lock()
		if !proc.exited {
			killProcessGroup(proc.cmd)
		}
		proc.mu.Unlock()
		return nil, ctx.Err()
	case <-timer.C:
		return map[string]any{
			"command_id": proc.id,
			"status":     "running",
			"stdout":     truncateStr(proc.stdout.String(), 64000),
			"stderr":     truncateStr(proc.stderr.String(), 64000),
		}, nil
	}
}

func (e *Executor) toolCommandStatus(ctx context.Context, args map[string]any) (map[string]any, error) {
	id := strArg(args, "command_id", "CommandId")
	waitSec := intArg(args, 5, "wait_seconds", "WaitDurationSeconds")
	if waitSec < 0 {
		waitSec = 0
	}
	if waitSec > 60 {
		waitSec = 60
	}

	e.procMu.Lock()
	proc := e.procs[id]
	e.procMu.Unlock()
	if proc == nil {
		return nil, fmt.Errorf("running command_id=%q not found", id)
	}

	if waitSec > 0 {
		timer := time.NewTimer(time.Duration(waitSec) * time.Second)
		select {
		case <-proc.done:
		case <-ctx.Done():
			timer.Stop()
			return nil, ctx.Err()
		case <-timer.C:
		}
		timer.Stop()
	}

	proc.mu.Lock()
	exited := proc.exited
	exitCode := proc.exitCode
	proc.mu.Unlock()
	status := "running"
	if exited {
		status = "completed"
	}
	return map[string]any{
		"command_id": proc.id,
		"status":     status,
		"exit_code":  exitCode,
		"stdout":     truncateStr(proc.stdout.String(), 64000),
		"stderr":     truncateStr(proc.stderr.String(), 64000),
	}, nil
}

func (e *Executor) toolSendCommandInput(ctx context.Context, args map[string]any) (map[string]any, error) {
	id := strArg(args, "command_id", "CommandId")
	input := strArg(args, "input", "Input")
	terminate := boolArg(args, "terminate", "Terminate")
	waitMs := intArg(args, 500, "wait_ms", "WaitMs")

	e.procMu.Lock()
	proc := e.procs[id]
	e.procMu.Unlock()
	if proc == nil {
		return nil, fmt.Errorf("command_id=%q not found", id)
	}

	var stdin io.WriteCloser
	proc.mu.Lock()
	if terminate {
		if !proc.exited {
			killProcessGroup(proc.cmd)
		}
	} else if input != "" && !proc.exited {
		stdin = proc.stdin
	}
	proc.mu.Unlock()

	if stdin != nil {
		// Write to stdin outside proc.mu so a full pipe buffer cannot deadlock while holding the lock.
		_, _ = io.WriteString(stdin, input)
	}

	if waitMs > 0 {
		timer := time.NewTimer(time.Duration(waitMs) * time.Millisecond)
		select {
		case <-proc.done:
		case <-ctx.Done():
			timer.Stop()
			return nil, ctx.Err()
		case <-timer.C:
		}
		timer.Stop()
	}
	return e.toolCommandStatus(ctx, map[string]any{"command_id": id, "wait_seconds": 0})
}

func (e *Executor) toolRunPython(ctx context.Context, args map[string]any) (map[string]any, error) {
	code := strArg(args, "code", "Code")
	wd := e.defaultWorkDir(args)
	cctx, cancel := context.WithTimeout(ctx, 60*time.Second)
	defer cancel()

	cmd := exec.CommandContext(cctx, "python3", "-c", code)
	cmd.Dir = wd
	cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
	cmd.Cancel = func() error {
		killProcessGroup(cmd)
		return nil
	}
	cmd.WaitDelay = 2 * time.Second
	stdout := newCappedBuffer(maxBgOutputBytes)
	stderr := newCappedBuffer(maxBgOutputBytes)
	cmd.Stdout = stdout
	cmd.Stderr = stderr
	err := cmd.Run()
	exitCode := 0
	if err != nil {
		if ee, ok := err.(*exec.ExitError); ok {
			exitCode = ee.ExitCode()
		} else {
			exitCode = 1
		}
	}
	return map[string]any{
		"stdout":    truncateStr(stdout.String(), 64000),
		"stderr":    truncateStr(stderr.String(), 64000),
		"exit_code": exitCode,
	}, nil
}

func isPathWithin(root, candidate string) bool {
	rel, err := filepath.Rel(root, candidate)
	if err != nil {
		return false
	}
	return rel == "." || (rel != ".." && !strings.HasPrefix(rel, ".."+string(os.PathSeparator)))
}

// resolvePathSafely converts rawPath to an absolute path and normalizes it with EvalSymlinks.
// If the target does not exist yet, it resolves the nearest existing ancestor directory,
// rejecting any symlink (including dangling symlinks) encountered along the path.
func resolvePathSafely(rawPath string) (string, error) {
	trimmed := strings.TrimSpace(rawPath)
	if trimmed == "" || strings.IndexByte(trimmed, 0) != -1 {
		return "", fmt.Errorf("invalid path")
	}
	absPath, err := filepath.Abs(expandHome(trimmed))
	if err != nil {
		return "", fmt.Errorf("failed to resolve path: %w", err)
	}
	if resolved, err := filepath.EvalSymlinks(absPath); err == nil {
		return resolved, nil
	}

	cur := absPath
	var tail []string
	for {
		if fi, lerr := os.Lstat(cur); lerr == nil && fi.Mode()&os.ModeSymlink != 0 {
			return "", fmt.Errorf("dangling symlink pointing to a non-existent target is not allowed: %s", rawPath)
		}
		parent := filepath.Dir(cur)
		if parent == cur {
			return "", fmt.Errorf("cannot resolve parent path: %s", rawPath)
		}
		tail = append([]string{filepath.Base(cur)}, tail...)
		cur = parent
		if resolvedParent, rerr := filepath.EvalSymlinks(cur); rerr == nil {
			check := resolvedParent
			for _, seg := range tail {
				check = filepath.Join(check, seg)
				if fi, lerr := os.Lstat(check); lerr == nil && fi.Mode()&os.ModeSymlink != 0 {
					return "", fmt.Errorf("path access through a symlink is not allowed: %s", rawPath)
				}
			}
			return check, nil
		}
	}
}

func resolvePathBestEffort(p string) string {
	abs, err := filepath.Abs(expandHome(p))
	if err != nil {
		return filepath.Clean(p)
	}
	if resolved, err := filepath.EvalSymlinks(abs); err == nil {
		return resolved
	}
	cur := abs
	var tail []string
	for {
		parent := filepath.Dir(cur)
		if parent == cur {
			return abs
		}
		tail = append([]string{filepath.Base(cur)}, tail...)
		cur = parent
		if resolvedParent, err := filepath.EvalSymlinks(cur); err == nil {
			return filepath.Join(append([]string{resolvedParent}, tail...)...)
		}
	}
}

func sensitivePathDenylist() []string {
	var list []string
	if home, err := os.UserHomeDir(); err == nil && home != "" {
		list = append(list,
			filepath.Join(home, ".ssh"),
			filepath.Join(home, ".gnupg"),
			filepath.Join(home, ".aws"),
			filepath.Join(home, ".config", "gemini-remote"),
		)
	}
	if xdg := strings.TrimSpace(os.Getenv("XDG_CONFIG_HOME")); xdg != "" {
		list = append(list, filepath.Join(xdg, "gemini-remote"))
	}
	return list
}

func isSensitivePath(rawAbs, resolved string) bool {
	for _, rawDeny := range sensitivePathDenylist() {
		denyAbs, err := filepath.Abs(rawDeny)
		if err == nil {
			if isPathWithin(denyAbs, rawAbs) || isPathWithin(denyAbs, resolved) {
				return true
			}
		}
		denyResolved := resolvePathBestEffort(rawDeny)
		if isPathWithin(denyResolved, rawAbs) || isPathWithin(denyResolved, resolved) {
			return true
		}
	}
	return false
}
