package computeruse

import (
	"context"
	"errors"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/cua"
	"strings"
	"sync"
	"time"
)

// Decision은 앱 허락 카드에서 사용자가 고른 답이다.
type Decision string

const (
	AllowOnce   Decision = "once"   // 이번 작업이 끝날 때까지
	AllowChat   Decision = "chat"   // 이 대화에서 계속
	AllowAlways Decision = "always" // 설정에 저장
	Deny        Decision = "deny"
)

// Control은 지금 누가 마우스와 키보드를 잡고 있는지다.
type Control string

const (
	ControlGemini    Control = "gemini"
	ControlRequested Control = "requested" // Gemini가 사용자에게 직접 해 달라고 부탁한 상태
	ControlUser      Control = "user"
)

// Eligibility는 Google이 이 계정에 컴퓨터 사용을 열어 주었는지다.
type Eligibility string

const (
	EligibilityUnknown Eligibility = "unknown"
	EligibilityYes     Eligibility = "yes"
	EligibilityNo      Eligibility = "no"
	// EligibilityLanguage는 계정에는 열렸지만 지금 쓰는 언어에서는 닫힌 경우다.
	EligibilityLanguage Eligibility = "language"
)

// ConsentRequest는 사용자의 답을 기다리는 앱 허락 하나다.
type ConsentRequest struct {
	ID        string `json:"id"`
	SessionID string `json:"session_id"`
	App       App    `json:"app"`
}

// State는 화면에 보여 줄 컴퓨터 사용 상태다.
type State struct {
	Enabled      bool            `json:"enabled"`
	AllowAllApps bool            `json:"allow_all_apps"`
	AllowedApps  []App           `json:"allowed_apps"`
	BlockedApps  []App           `json:"blocked_apps"`
	Eligibility  Eligibility     `json:"eligibility"`
	Active       bool            `json:"active"`
	SessionID    string          `json:"session_id,omitempty"`
	Control      Control         `json:"control,omitempty"`
	RequestKind  string          `json:"request_kind,omitempty"`
	Pending      *ConsentRequest `json:"pending,omitempty"`
	// StoppedReason은 앱이 스스로 멈춘 이유다(locked, no_display).
	StoppedReason string `json:"stopped_reason,omitempty"`
	// FastMode는 이 앱에서 시킨 작업을 실시간 API로 처리할지다.
	FastMode bool     `json:"fast_mode"`
	Live     LiveInfo `json:"live"`
}

// LiveInfo는 빠른 모드의 준비 상태와 이번 달 사용량이다. 금액은 공개 요금으로 어림한 값이다.
type LiveInfo struct {
	HasKey bool    `json:"has_key"`
	Runs   int     `json:"runs"`
	USD    float64 `json:"usd"`
}

// SettingsPatch는 바꿀 설정만 담는다. nil은 그대로 둔다.
type SettingsPatch struct {
	Enabled      *bool  `json:"enabled"`
	AllowAllApps *bool  `json:"allow_all_apps"`
	AllowedApps  *[]App `json:"allowed_apps"`
	BlockedApps  *[]App `json:"blocked_apps"`
	FastMode     *bool  `json:"fast_mode"`
}

// 모델에게 그대로 전달되는 거절 이유다. 앞의 이름은 macOS 앱의 오류 코드와 같다.
var (
	ErrDisabled     = errors.New("COMPUTER_USE_DISABLED: computer use is turned off on this computer. Do not retry; tell the user to turn it on in Settings > Computer use")
	ErrStopped      = errors.New("USER_STOPPED: the user stopped this task. Do not retry; end your turn")
	ErrLocked       = errors.New("SCREEN_LOCKED: computer use was stopped because the screen is locked. Ask the user to unlock it and try again")
	ErrNoDisplay    = errors.New("NO_HOST_DISPLAY: computer use was stopped because no display is turned on. Ask the user to turn on a display and try again")
	ErrBusy         = errors.New("USER_CONSENT_REQUIRED: another chat is using the computer right now. Try again after it finishes")
	ErrNoAnswer     = errors.New("USER_CONSENT_REQUIRED: the user did not answer the permission request in time. Ask the user to open the Gemini app and try again")
	ErrHandedBack   = errors.New("USER_TAKE_OVER_ACTIVE: the user took control and has now handed it back, so the screen may have changed. This action was not performed. Take a new screenshot first")
	ErrCutShort     = errors.New("USER_TAKE_OVER_ACTIVE: the user took control while this action was running and has now handed it back. The action may already have taken effect. Take a new screenshot and check before repeating it")
	ErrNoTakeover   = errors.New("USER_TAKE_OVER_ACTIVE: the user did not hand back control in time. End your turn and tell the user what is left to do")
	ErrUnknownApp   = errors.New("NO_TARGET_APP: no installed application has exactly that name")
	ErrScriptScope  = errors.New("SECURITY_BLOCKED: scripts can reach any application, so they are not available here. Use the individual tools (click, type, open_app) instead")
	ErrNoWindows    = errors.New("SECURITY_BLOCKED: this desktop does not report which application would receive the input, so computer use needs the \"Allow all apps\" setting")
	ErrScreenUnread = errors.New("SECURITY_BLOCKED: the open windows could not be read just now, so this action was not performed. Try again in a moment")
)

const (
	defaultConsentTimeout  = 5 * time.Minute
	defaultTakeoverTimeout = 10 * time.Minute
	defaultIdleTimeout     = 3 * time.Minute
	stopHold               = time.Minute
)

// Guard는 컴퓨터 사용 도구가 실행되기 전에 거치는 문지기다.
type Guard struct {
	cfg     *config.Config
	catalog *Catalog

	readScreen     func(context.Context) (*cua.Screen, error)
	defaultBrowser func(context.Context) string
	notify         func(title, body string)

	consentTimeout, takeoverTimeout, idleTimeout time.Duration

	mu sync.Mutex
	// changed는 상태가 바뀔 때마다 닫히고 새로 만들어져, 기다리던 호출을 모두 깨운다.
	changed       chan struct{}
	onChange      func()
	liveInfo      func() LiveInfo
	seq           uint64
	eligibility   Eligibility
	session       string
	control       Control
	requestKind   string
	stoppedReason string
	pending       *ConsentRequest
	answer        Decision
	idleTimer     *time.Timer
	cancelRun     context.CancelFunc
	onceAllowed   map[string]map[string]bool
	chatAllowed   map[string]map[string]bool
	stopped       map[string]time.Time
}

// NewGuard는 설정을 공유하는 문지기를 만든다.
func NewGuard(cfg *config.Config, notify func(title, body string)) *Guard {
	if notify == nil {
		notify = func(string, string) {}
	}
	return &Guard{
		cfg: cfg, catalog: NewCatalog(),
		readScreen: cua.ReadScreen, defaultBrowser: cua.DefaultBrowserDesktopID, notify: notify,
		consentTimeout: defaultConsentTimeout, takeoverTimeout: defaultTakeoverTimeout, idleTimeout: defaultIdleTimeout,
		changed: make(chan struct{}), eligibility: EligibilityUnknown,
		onceAllowed: make(map[string]map[string]bool), chatAllowed: make(map[string]map[string]bool),
		stopped: make(map[string]time.Time),
	}
}

// SetOnChange는 화면에 알릴 상태가 바뀔 때 부를 함수를 정한다.
func (g *Guard) SetOnChange(fn func()) {
	g.mu.Lock()
	g.onChange = fn
	g.mu.Unlock()
}

// update는 잠근 채로 상태를 바꾸고, 잠금을 푼 뒤 기다리던 쪽과 화면에 알린다.
func (g *Guard) update(fn func()) {
	g.mu.Lock()
	fn()
	close(g.changed)
	g.changed = make(chan struct{})
	notify := g.onChange
	g.mu.Unlock()
	if notify != nil {
		notify()
	}
}

// SetLiveInfo는 빠른 모드 상태를 읽을 함수를 정한다.
func (g *Guard) SetLiveInfo(fn func() LiveInfo) {
	g.mu.Lock()
	g.liveInfo = fn
	g.mu.Unlock()
}

// State는 현재 상태의 복사본이다.
func (g *Guard) State() State {
	if g == nil {
		return State{AllowedApps: []App{}, BlockedApps: []App{}, Eligibility: EligibilityUnknown}
	}
	set := g.cfg.GetComputerUse()
	g.mu.Lock()
	defer g.mu.Unlock()
	st := State{
		Enabled: set.Enabled, AllowAllApps: set.AllowAllApps,
		AllowedApps: append([]App{}, set.AllowedApps...), BlockedApps: append([]App{}, set.BlockedApps...),
		Eligibility: g.eligibility, Active: g.session != "", SessionID: g.session,
		Control: g.control, RequestKind: g.requestKind, StoppedReason: g.stoppedReason,
		FastMode: set.FastMode,
	}
	if g.liveInfo != nil {
		st.Live = g.liveInfo()
	}
	if g.pending != nil {
		p := *g.pending
		st.Pending = &p
	}
	return st
}

// Apps는 설정에서 고를 수 있는 설치된 앱 목록이다.
func (g *Guard) Apps() []App { return g.catalog.List() }

// SetEligibility는 계정 확인 결과를 기억한다. 바뀌었으면 true를 돌려준다.
func (g *Guard) SetEligibility(e Eligibility) bool {
	g.mu.Lock()
	same := g.eligibility == e
	g.mu.Unlock()
	if same {
		return false
	}
	g.update(func() { g.eligibility = e })
	return true
}

// Advertise는 서버에 컴퓨터 사용을 할 수 있다고 알려도 되는지다.
// 사용자가 켰고, Google이 이 계정에 열어 준 것을 확인했을 때만 알린다.
func (g *Guard) Advertise() bool {
	if !g.cfg.GetComputerUse().Enabled {
		return false
	}
	g.mu.Lock()
	defer g.mu.Unlock()
	return g.eligibility == EligibilityYes
}

func without(list []App, drop []App) []App {
	var out []App
	for _, a := range list {
		if !containsApp(drop, a.ID) {
			out = append(out, a)
		}
	}
	return out
}

func containsApp(list []App, id string) bool {
	for _, a := range list {
		if a.ID == id {
			return true
		}
	}
	return false
}

func cleanApps(list []App) []App {
	var out []App
	for _, a := range list {
		a.ID, a.Name = normalizeID(a.ID), strings.TrimSpace(a.Name)
		if a.ID == "" || containsApp(out, a.ID) {
			continue
		}
		if a.Name == "" {
			a.Name = a.ID
		}
		out = append(out, a)
	}
	return out
}

func (g *Guard) save(change func(*config.ComputerUseConfig)) error {
	prev := g.cfg.GetComputerUse()
	next := g.cfg.GetComputerUse()
	change(&next)
	g.cfg.SetComputerUse(next)
	if err := g.cfg.Save(); err != nil {
		g.cfg.SetComputerUse(prev)
		return fmt.Errorf("설정 저장 실패: %w", err)
	}
	return nil
}

// UpdateSettings는 설정을 저장한다. 끄면 하던 조작도 바로 멈춘다.
// 같은 앱이 허용과 차단에 함께 있지 않도록, 나중에 바꾼 쪽을 따른다.
func (g *Guard) UpdateSettings(p SettingsPatch) error {
	err := g.save(func(c *config.ComputerUseConfig) {
		if p.Enabled != nil {
			c.Enabled = *p.Enabled
		}
		if p.AllowAllApps != nil {
			c.AllowAllApps = *p.AllowAllApps
		}
		if p.FastMode != nil {
			c.FastMode = *p.FastMode
		}
		if p.AllowedApps != nil {
			c.AllowedApps = cleanApps(*p.AllowedApps)
			c.BlockedApps = without(c.BlockedApps, c.AllowedApps)
		}
		if p.BlockedApps != nil {
			c.BlockedApps = cleanApps(*p.BlockedApps)
			c.AllowedApps = without(c.AllowedApps, c.BlockedApps)
		}
	})
	if err != nil {
		return err
	}
	g.update(func() {
		set := g.cfg.GetComputerUse()
		if !set.Enabled {
			g.endLocked()
			clear(g.onceAllowed)
			clear(g.chatAllowed)
		}
		// 허용 목록에서 뺀 앱은 대화에 남은 허락도 함께 거둔다.
		if p.AllowedApps != nil || p.BlockedApps != nil || p.AllowAllApps != nil {
			clear(g.onceAllowed)
			clear(g.chatAllowed)
			if g.cancelRun != nil && !set.AllowAllApps {
				g.cancelRun()
			}
		}
		// 허락을 묻는 중에 "모든 앱 허용"을 고르면 그 질문도 허용으로 끝낸다.
		if set.Enabled && set.AllowAllApps && g.pending != nil && g.answer == "" {
			g.answer = AllowOnce
		}
	})
	return nil
}

// endLocked는 조작을 끝낸다. 실행 중인 동작과 기다리던 허락도 함께 정리한다.
func (g *Guard) endLocked() {
	if g.cancelRun != nil {
		g.cancelRun()
	}
	if g.idleTimer != nil {
		g.idleTimer.Stop()
		g.idleTimer = nil
	}
	delete(g.onceAllowed, g.session)
	g.session, g.control, g.requestKind, g.pending, g.answer = "", "", "", nil, ""
}

// Answer는 허락 카드의 답을 받는다. 이미 끝난 질문이면 오류다.
func (g *Guard) Answer(id string, d Decision) error {
	switch d {
	case AllowOnce, AllowChat, AllowAlways, Deny:
	default:
		return fmt.Errorf("알 수 없는 답입니다: %q", d)
	}
	g.mu.Lock()
	if g.pending == nil || g.pending.ID != id || g.answer != "" {
		g.mu.Unlock()
		return errors.New("이미 끝난 허락 요청입니다")
	}
	app := g.pending.App
	g.mu.Unlock()
	if d == AllowAlways {
		if err := g.save(func(c *config.ComputerUseConfig) {
			if !containsApp(c.AllowedApps, app.ID) {
				c.AllowedApps = append(c.AllowedApps, app)
			}
		}); err != nil {
			return err
		}
	}
	g.update(func() {
		if g.pending != nil && g.pending.ID == id {
			g.answer = d
		}
	})
	return nil
}

// TakeControl은 사용자가 마우스와 키보드를 가져간다. 실행 중인 동작은 바로 끊는다.
func (g *Guard) TakeControl() error {
	err := errors.New("지금은 컴퓨터 사용 중이 아닙니다")
	g.update(func() {
		if g.session == "" {
			return
		}
		err = nil
		g.control = ControlUser
		if g.idleTimer != nil {
			g.idleTimer.Stop()
		}
		if g.cancelRun != nil {
			g.cancelRun()
		}
	})
	return err
}

// HandBack은 Gemini에게 다시 맡긴다.
func (g *Guard) HandBack() error {
	err := errors.New("직접 제어 중이 아닙니다")
	g.update(func() {
		if g.session == "" || g.control == ControlGemini {
			return
		}
		err = nil
		g.control, g.requestKind = ControlGemini, ""
		g.restartIdleLocked()
	})
	return err
}

// Stop은 이 작업의 컴퓨터 사용을 멈춘다. Gemini가 계속 시도하는 동안에는 계속 거절한다.
func (g *Guard) Stop() {
	g.update(func() {
		sessionID := g.session
		if g.pending != nil {
			sessionID = g.pending.SessionID
		}
		if sessionID != "" {
			g.stopped[sessionID] = time.Now().Add(stopHold)
		}
		g.endLocked()
	})
}

// DismissStopped는 "멈췄습니다" 안내를 닫는다.
func (g *Guard) DismissStopped() {
	g.update(func() { g.stoppedReason = "" })
}
