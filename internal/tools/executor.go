package tools

import (
	"bytes"
	"context"
	"github.com/sam/gemini-remote-linux/internal/auth"
	"github.com/sam/gemini-remote-linux/internal/chrome"
	"github.com/sam/gemini-remote-linux/internal/computeruse"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/mcp"
	"github.com/sam/gemini-remote-linux/internal/scotty"
	"io"
	"net/http"
	"os"
	"os/exec"
	"sync"
	"syscall"
	"time"
	"unsafe"
)

func NewExecutor(cfg *config.Config, authMgr *auth.Manager, uploader *scotty.Uploader, mcpReg *mcp.Registry) *Executor {
	var rt http.RoundTripper = http.DefaultTransport
	if base, ok := http.DefaultTransport.(*http.Transport); ok {
		tr := base.Clone()
		tr.Proxy = config.ProxyFunc()
		rt = tr
	}
	return &Executor{
		cfg:         cfg,
		authMgr:     authMgr,
		uploader:    uploader,
		mcpReg:      mcpReg,
		httpClient:  &http.Client{Timeout: 60 * time.Second, Transport: rt},
		procs:       make(map[string]*bgProcess),
		computerUse: computeruse.NewGuard(cfg, NotifyDesktop),
		tasks:       NewTaskRegistry(),
		goals:       NewGoalsStore(),
		diffs:       NewDiffTracker(),
	}
}

func (e *Executor) getHTTPClient() *http.Client {
	if e.httpClient != nil {
		return e.httpClient
	}
	var rt http.RoundTripper = http.DefaultTransport
	if base, ok := http.DefaultTransport.(*http.Transport); ok {
		tr := base.Clone()
		tr.Proxy = config.ProxyFunc()
		rt = tr
	}
	return &http.Client{Timeout: 60 * time.Second, Transport: rt}
}

// CallRequest corresponds to a single RobinOp.ClientFunctionCallArgs.FunctionCall.
type CallRequest struct {
	ID   string
	Name string
	Args map[string]any
	// SessionID identifies the calling conversation for per-conversation Computer Use approval.
	SessionID string
}

// CallResponse corresponds to a single ClientFunctionCallResult.FunctionResponse.
type CallResponse struct {
	ID          string
	Name        string
	Response    map[string]any
	Attachments []scotty.BlobAttachment
	UIState     string
}

const (
	maxBgOutputBytes   = 256 * 1024
	maxRunningProcs    = 16
	maxTrackedProcs    = 64
	procRetainTTL      = 10 * time.Minute
	maxReadFileBytes   = 10 * 1024 * 1024 // 10MB (read_file, view_file, replace, grep)
	maxUploadFileBytes = 50 * 1024 * 1024 // 50MB (upload_to_drive)
	maxDriveBodyBytes  = 50 * 1024 * 1024 // 50MB (download_from_drive, export_from_drive)
)

// cappedBuffer guards concurrent reads/writes of child stdout/stderr and caps total retained bytes.
type cappedBuffer struct {
	mu        sync.Mutex
	buf       bytes.Buffer
	maxBytes  int
	truncated bool
}

func newCappedBuffer(maxBytes int) *cappedBuffer {
	return &cappedBuffer{maxBytes: maxBytes}
}

func (cb *cappedBuffer) Write(p []byte) (int, error) {
	cb.mu.Lock()
	defer cb.mu.Unlock()
	if cb.maxBytes <= 0 {
		return cb.buf.Write(p)
	}
	rem := cb.maxBytes - cb.buf.Len()
	if rem > 0 {
		if len(p) <= rem {
			_, _ = cb.buf.Write(p)
		} else {
			_, _ = cb.buf.Write(p[:rem])
			cb.truncated = true
		}
	} else if len(p) > 0 {
		cb.truncated = true
	}
	return len(p), nil
}

func (cb *cappedBuffer) String() string {
	cb.mu.Lock()
	defer cb.mu.Unlock()
	s := cb.buf.String()
	if cb.truncated {
		return s + "\n...[output capped]"
	}
	return s
}

type bgProcess struct {
	mu         sync.Mutex
	id         string
	cmd        *exec.Cmd
	stdin      io.WriteCloser
	stdout     *cappedBuffer
	stderr     *cappedBuffer
	done       chan struct{}
	exitCode   int
	exited     bool
	finishedAt time.Time
}

// Executor implements the macOS Gemini.app DesktopToolServiceImpl tool suite on Linux.
type Executor struct {
	cfg              *config.Config
	authMgr          *auth.Manager
	uploader         *scotty.Uploader
	mcpReg           *mcp.Registry
	httpClient       *http.Client
	onFoldersChanged func()
	computerUse      *computeruse.Guard
	chrome           *chrome.Controller
	tasks            *TaskRegistry
	goals            *GoalsStore
	diffs            *DiffTracker

	procMu        sync.Mutex
	procs         map[string]*bgProcess
	startingProcs int
}

const (
	waitidPPid    = 1
	waitidWExited = 4
	waitidWNoWait = 0x01000000
)

// waitForProcessExitNoReap blocks until cmd exits without reaping the zombie,
// so the child PID/PGID cannot be recycled before proc.exited is set under lock.
func waitForProcessExitNoReap(cmd *exec.Cmd) error {
	if cmd == nil || cmd.Process == nil || cmd.Process.Pid <= 0 {
		return nil
	}
	var si [128]byte
	pid := uintptr(cmd.Process.Pid)
	for {
		_, _, errno := syscall.Syscall6(
			syscall.SYS_WAITID,
			waitidPPid,
			pid,
			uintptr(unsafe.Pointer(&si[0])),
			waitidWExited|waitidWNoWait,
			0,
			0,
		)
		if errno == 0 {
			return nil
		}
		if errno == syscall.EINTR {
			continue
		}
		return errno
	}
}

func killProcessGroup(cmd *exec.Cmd) {
	if cmd == nil || cmd.Process == nil {
		return
	}
	pid := cmd.Process.Pid
	if pid > 0 {
		_ = syscall.Kill(-pid, syscall.SIGKILL)
	}
	_ = cmd.Process.Kill()
}

// Close terminates and cleans up all running background process groups.
func (e *Executor) Close() {
	e.procMu.Lock()
	procs := make([]*bgProcess, 0, len(e.procs))
	for _, p := range e.procs {
		procs = append(procs, p)
	}
	e.procs = make(map[string]*bgProcess)
	e.procMu.Unlock()

	for _, p := range procs {
		p.mu.Lock()
		if !p.exited {
			killProcessGroup(p.cmd)
		}
		if p.stdin != nil {
			_ = p.stdin.Close()
			p.stdin = nil
		}
		p.mu.Unlock()
	}
}

func (e *Executor) runningProcsLocked() int {
	n := 0
	for _, p := range e.procs {
		p.mu.Lock()
		running := !p.exited
		p.mu.Unlock()
		if running {
			n++
		}
	}
	return n
}

// Tasks returns the background task registry for this executor.
func (e *Executor) Tasks() *TaskRegistry {
	return e.tasks
}

// Goals returns the per-scope goals and checklist store for this executor.
func (e *Executor) Goals() *GoalsStore {
	return e.goals
}

// Diffs returns the cumulative file diff tracker for this executor.
func (e *Executor) Diffs() *DiffTracker {
	return e.diffs
}

// ComputerUse returns the guard controlling screen automation tools.
func (e *Executor) ComputerUse() *computeruse.Guard {
	return e.computerUse
}

// NotifyDesktop shows a desktop notification even when the app window is hidden.
func NotifyDesktop(title, body string) {
	if os.Getenv("GEMINI_DISABLE_NOTIFICATIONS") == "1" {
		return
	}
	bin, err := exec.LookPath("notify-send")
	if err != nil {
		return
	}
	go func() {
		ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
		defer cancel()
		_ = exec.CommandContext(ctx, bin, "--app-name=Gemini", title, body).Run()
	}()
}

func (e *Executor) pruneExitedProcsLocked() {
	now := time.Now()
	for id, p := range e.procs {
		p.mu.Lock()
		exited := p.exited
		fin := p.finishedAt
		p.mu.Unlock()
		if exited && !fin.IsZero() && now.Sub(fin) > procRetainTTL {
			delete(e.procs, id)
		}
	}
	for len(e.procs) >= maxTrackedProcs {
		var oldestID string
		var oldestTime time.Time
		for id, p := range e.procs {
			p.mu.Lock()
			exited := p.exited
			fin := p.finishedAt
			p.mu.Unlock()
			if exited && (oldestID == "" || fin.Before(oldestTime)) {
				oldestID = id
				oldestTime = fin
			}
		}
		if oldestID == "" {
			break
		}
		delete(e.procs, oldestID)
	}
}

func (e *Executor) SetOnFoldersChanged(fn func()) {
	e.onFoldersChanged = fn
}
