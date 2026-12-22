package computeruse

import (
	"context"
	"errors"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/cua"
	"strings"
	"time"
)

// EndTurn은 대화의 이번 작업이 끝났음을 알린다. "한 번 허용"은 여기서 사라진다.
func (g *Guard) EndTurn(sessionID string) {
	if g == nil {
		return
	}
	g.mu.Lock()
	_, once := g.onceAllowed[sessionID]
	_, stopped := g.stopped[sessionID]
	mine := sessionID != "" && g.session == sessionID
	g.mu.Unlock()
	if !once && !stopped && !mine {
		return
	}
	g.update(func() {
		delete(g.onceAllowed, sessionID)
		delete(g.stopped, sessionID)
		if g.session == sessionID {
			g.endLocked()
		}
	})
}

func (g *Guard) restartIdleLocked() {
	if g.idleTimer != nil {
		g.idleTimer.Stop()
	}
	sessionID := g.session
	var timer *time.Timer
	timer = time.AfterFunc(g.idleTimeout, func() {
		g.mu.Lock()
		current := g.idleTimer == timer && g.session == sessionID
		g.mu.Unlock()
		if current {
			g.EndTurn(sessionID)
		}
	})
	g.idleTimer = timer
}

func (g *Guard) allowed(sessionID string, app App) bool {
	set := g.cfg.GetComputerUse()
	if set.AllowAllApps || containsApp(set.AllowedApps, app.ID) {
		return true
	}
	g.mu.Lock()
	defer g.mu.Unlock()
	return g.onceAllowed[sessionID][app.ID] || g.chatAllowed[sessionID][app.ID]
}

func (g *Guard) blockedError(app App) error {
	switch g.catalog.block(app) {
	case blockSecret:
		return fmt.Errorf("SECURITY_BLOCKED: computer use cannot use %s because it handles passwords. Do not retry; ask the user to do this step", app.Name)
	case blockTerminal:
		return fmt.Errorf("SECURITY_BLOCKED: computer use cannot control the terminal %s. Use client:run_command instead", app.Name)
	case blockSelf:
		return fmt.Errorf("SECURITY_BLOCKED: computer use cannot control the Gemini app itself (%s)", app.Name)
	}
	if containsApp(g.cfg.GetComputerUse().BlockedApps, app.ID) {
		return fmt.Errorf("SECURITY_BLOCKED: the user blocked %s in Settings > Computer use. Do not retry", app.Name)
	}
	return nil
}

// hiddenFromView는 화면을 Gemini에게 보내면 안 되는 앱인지다.
func (g *Guard) hiddenFromView(app App) bool {
	return g.catalog.block(app) == blockSecret || containsApp(g.cfg.GetComputerUse().BlockedApps, app.ID)
}

func (g *Guard) viewError(scr *cua.Screen) error {
	for _, w := range scr.Windows {
		if app := g.catalog.ForWindow(w.Class); g.hiddenFromView(app) {
			return fmt.Errorf("SECURITY_BLOCKED: the screen cannot be read while %s is visible. Ask the user to hide it and try again", app.Name)
		}
	}
	return nil
}

// FrontApp은 앞 창의 클래스다. 그 앱을 이 작업이 쓰도록 허락받았고 화면을 보내도 될 때만 ok 다.
func (g *Guard) FrontApp(ctx context.Context, sessionID string) (string, bool) {
	scr, err := g.readScreen(ctx)
	if err != nil || scr.Locked || g.viewError(scr) != nil {
		return "", false
	}
	class := scr.FocusedClass()
	app := g.appForClass(class)
	if class == "" || g.blockedError(app) != nil || !g.allowed(sessionID, app) {
		return "", false
	}
	return class, true
}

// ViewAllowed는 방금 끝난 동작 뒤의 화면을 보내도 되는지다.
func (g *Guard) ViewAllowed(ctx context.Context) bool {
	scr, err := g.readScreen(ctx)
	if err != nil {
		return errors.Is(err, cua.ErrNoWindowList) && g.cfg.GetComputerUse().AllowAllApps
	}
	return !scr.Locked && g.viewError(scr) == nil
}

// RedactUIState는 다른 작업 공간에 있는 가려야 할 앱의 창 제목을 목록에서 뺀다.
func (g *Guard) RedactUIState(state string) string {
	lines := strings.Split(state, "\n")
	out := lines[:0]
	for _, line := range lines {
		if rest, ok := strings.CutPrefix(line, "  - ["); ok {
			if class, _, ok := strings.Cut(rest, "]"); ok && g.hiddenFromView(g.catalog.ForWindow(class)) {
				continue
			}
		}
		out = append(out, line)
	}
	return strings.Join(out, "\n")
}

// launchTarget은 open_app이 실제로 실행할 앱을 정한다. 허락받은 앱과 여는 앱이 항상 같게 한다.
func (g *Guard) launchTarget(ctx context.Context, name string) (App, string, error) {
	if strings.EqualFold(name, "default_web_browser") {
		name = g.defaultBrowser(ctx)
	}
	app, launchID, ok := g.catalog.ForLaunch(name)
	if !ok {
		return App{}, "", ErrUnknownApp
	}
	return app, launchID, nil
}

// AwaitFront는 방금 연 앱의 창이 키보드 입력을 받을 때까지 기다린다. 그대로면 ctx가 끝날 때 오류를 돌려준다.
func (g *Guard) AwaitFront(ctx context.Context, name string) error {
	app, _, err := g.launchTarget(ctx, name)
	if err != nil {
		return err
	}
	for {
		if scr, err := g.readScreen(ctx); err == nil && !scr.Locked && scr.FocusedClass() != "" && g.appForClass(scr.FocusedClass()).ID == app.ID {
			return nil
		}
		select {
		case <-time.After(100 * time.Millisecond):
		case <-ctx.Done():
			return fmt.Errorf("NOT_IN_FRONT: the window of %s is not in front. Take a new screenshot first", app.Name)
		}
	}
}

// desktopApp은 창이 없는 바탕·막대를 누를 때 허락을 묻는 이름이다.
var desktopApp = App{ID: "desktop", Name: "Desktop"}

func (g *Guard) appForClass(class string) App {
	if class == "" {
		return desktopApp
	}
	return g.catalog.ForWindow(class)
}

// targets는 이 호출이 건드릴 앱을 찾는다.
func (g *Guard) targets(tool string, args map[string]any, scr *cua.Screen) ([]App, error) {
	switch tool {
	case "type", "press_key", "key_down", "key_up", "hotkey", "get_clipboard", "set_clipboard":
		return []App{g.appForClass(scr.FocusedClass())}, nil
	case "click_element":
		el, ok := cua.LookupSOMElement(cua.ElementIndexArg(args))
		if !ok {
			return nil, nil // 요소가 없다는 오류는 도구가 알려 준다
		}
		return []App{g.appForClass(scr.ClassAt(el.X+el.Width/2, el.Y+el.Height/2))}, nil
	}
	var apps []App
	for _, pt := range cua.PointArgs(tool, args) {
		if app := g.appForClass(scr.ClassAtNorm(pt[0], pt[1])); !containsApp(apps, app.ID) {
			apps = append(apps, app)
		}
	}
	return apps, nil
}

func isViewTool(tool string) bool {
	return tool == "take_screenshot" || tool == "read_screen" || tool == "read_som"
}

// Permit은 통과한 도구 호출이다. 동작이 끝나면 Done을 부른다.
type Permit struct {
	Ctx context.Context
	// LaunchID는 open_app이 열 .desktop 이름이다.
	LaunchID string
	Done     func()
}

// Begin은 도구를 실행해도 되는지 확인하고, 필요하면 사용자의 답을 기다린다.
func (g *Guard) Begin(ctx context.Context, sessionID, tool string, args map[string]any) (*Permit, error) {
	if sessionID == "" {
		sessionID = "local"
	}
	set := g.cfg.GetComputerUse()
	if !set.Enabled {
		return nil, ErrDisabled
	}
	if tool == WebTool && !set.Chrome {
		return nil, ErrChromeOff
	}
	if err := g.checkSession(sessionID); err != nil {
		return nil, err
	}
	// 사용자가 직접 제어하는 동안에는 기다린다. 그 사이 화면이 바뀌었으니 누르는 동작은 다시 보게 한다.
	waited, err := g.waitForControl(ctx, sessionID)
	if err != nil {
		return nil, err
	}
	if waited && tool == WebTool {
		return nil, ErrWebHanded
	}
	if waited && !isViewTool(tool) && tool != "wait" {
		return nil, ErrHandedBack
	}

	permit := &Permit{}
	scr, scrErr := g.readScreen(ctx)
	if scrErr == nil {
		if err := g.checkScreen(scr); err != nil {
			return nil, err
		}
	}
	// 창을 구분할 수 없는 데스크톱에서는 막을 앱도 알아볼 수 없다. 사용자가 그 설명을 보고
	// "모든 앱 허용"을 켰을 때만 쓴다. 구분할 수 있는 데스크톱에서 잠깐 실패한 것이면 언제나 거절한다.
	noWindowList := errors.Is(scrErr, cua.ErrNoWindowList)
	switch {
	case tool == "wait":
	case scrErr != nil && !noWindowList:
		return nil, ErrScreenUnread
	case tool == WebTool:
		if err := g.blockedError(g.appForClass(chromeClass)); err != nil {
			return nil, err
		}
	case tool == "ui_control" && (!noWindowList || !set.AllowAllApps):
		// 스크립트는 중간에 터미널이나 비밀번호 앱도 건드릴 수 있어 여기서 막을 방법이 없다.
		return nil, ErrScriptScope
	case tool == "open_app":
		app, launchID, err := g.launchTarget(ctx, cua.AppNameArg(args))
		if err != nil {
			return nil, err
		}
		if err := g.ensureAllowed(ctx, sessionID, app); err != nil {
			return nil, err
		}
		permit.LaunchID = launchID
	case noWindowList:
		if !set.AllowAllApps {
			return nil, ErrNoWindows
		}
	case isViewTool(tool):
		if err := g.viewError(scr); err != nil {
			return nil, err
		}
	default:
		apps, err := g.targets(tool, args, scr)
		if err != nil {
			return nil, err
		}
		asked := false
		for _, app := range apps {
			asked = asked || !g.allowed(sessionID, app)
			if err := g.ensureAllowed(ctx, sessionID, app); err != nil {
				return nil, err
			}
		}
		// 답을 누르느라 Gemini 창이 앞에 왔을 수 있다. 그대로 치면 엉뚱한 창에 들어가므로 다시 본다.
		if asked {
			now, err := g.readScreen(ctx)
			if err != nil {
				return nil, ErrScreenUnread
			}
			if err := g.checkScreen(now); err != nil {
				return nil, err
			}
			again, err := g.targets(tool, args, now)
			if err != nil {
				return nil, err
			}
			for _, app := range again {
				if !containsApp(apps, app.ID) {
					return nil, fmt.Errorf("APP_CONSENT_GRANTED: the user allowed %s, but another window is in front now. This action was not performed. Use open_app to bring it forward or take a new screenshot", apps[0].Name)
				}
			}
		}
	}
	return g.start(ctx, sessionID, permit)
}

func (g *Guard) checkSession(sessionID string) error {
	g.mu.Lock()
	defer g.mu.Unlock()
	if until, ok := g.stopped[sessionID]; ok {
		if time.Now().Before(until) {
			g.stopped[sessionID] = time.Now().Add(stopHold)
			return ErrStopped
		}
		delete(g.stopped, sessionID)
	}
	if (g.session != "" && g.session != sessionID) || (g.pending != nil && g.pending.SessionID != sessionID) {
		return ErrBusy
	}
	return nil
}

func (g *Guard) checkScreen(scr *cua.Screen) error {
	reason, err := "", error(nil)
	switch {
	case scr.Locked:
		reason, err = "locked", ErrLocked
	case scr.NoDisplay:
		reason, err = "no_display", ErrNoDisplay
	default:
		return nil
	}
	g.update(func() {
		g.endLocked()
		g.stoppedReason = reason
	})
	return err
}

func (g *Guard) start(ctx context.Context, sessionID string, permit *Permit) (*Permit, error) {
	if err := g.checkSession(sessionID); err != nil {
		return nil, err
	}
	if !g.cfg.GetComputerUse().Enabled {
		return nil, ErrDisabled
	}
	runCtx, cancel := context.WithCancel(ctx)
	taken := false
	begin := func() {
		// 허락을 확인한 뒤에도 사용자가 제어권을 가져갔을 수 있다.
		if taken = g.session == sessionID && g.control != ControlGemini; taken {
			return
		}
		g.session, g.control, g.requestKind, g.stoppedReason = sessionID, ControlGemini, "", ""
		g.cancelRun = cancel
		g.restartIdleLocked()
	}
	g.mu.Lock()
	first := g.session != sessionID || g.stoppedReason != ""
	if !first {
		begin()
	}
	g.mu.Unlock()
	if first {
		g.update(begin) // 조작이 시작될 때만 화면에 알린다. 동작마다 알릴 필요는 없다.
	}
	if taken {
		cancel()
		if err := g.Interrupted(ctx, sessionID); err != nil {
			return nil, err
		}
		return nil, ErrHandedBack
	}
	permit.Ctx = runCtx
	permit.Done = func() {
		cancel()
		g.mu.Lock()
		if g.session == sessionID && g.control == ControlGemini {
			g.cancelRun = nil
			g.restartIdleLocked()
		}
		g.mu.Unlock()
	}
	return permit, nil
}

// Interrupted는 끊긴 동작이 사용자 때문이면 그 이유를 돌려준다.
func (g *Guard) Interrupted(ctx context.Context, sessionID string) error {
	if sessionID == "" {
		sessionID = "local"
	}
	if !g.cfg.GetComputerUse().Enabled {
		return ErrDisabled
	}
	if err := g.checkSession(sessionID); err != nil {
		return err
	}
	waited, err := g.waitForControl(ctx, sessionID)
	if err != nil {
		return err
	}
	if waited {
		return ErrHandedBack
	}
	return nil
}

// waitUntil은 조건이 맞을 때까지 상태 변화를 기다린다. ready는 잠긴 채로 불린다.
func (g *Guard) waitUntil(ctx context.Context, timeout time.Duration, ready func() bool) (timedOut bool, err error) {
	deadline := time.NewTimer(timeout)
	defer deadline.Stop()
	for {
		g.mu.Lock()
		done := ready()
		changed := g.changed
		g.mu.Unlock()
		if done {
			return false, nil
		}
		select {
		case <-changed:
		case <-deadline.C:
			return true, nil
		case <-ctx.Done():
			return false, ctx.Err()
		}
	}
}

func (g *Guard) waitForControl(ctx context.Context, sessionID string) (waited bool, err error) {
	timedOut, err := g.waitUntil(ctx, g.takeoverTimeout, func() bool {
		held := g.session == sessionID && g.control != ControlGemini
		waited = waited || held
		return !held
	})
	if err != nil {
		return waited, err
	}
	if timedOut {
		g.EndTurn(sessionID)
		return waited, ErrNoTakeover
	}
	if waited {
		return true, g.checkSession(sessionID) // 기다리는 동안 멈췄을 수 있다
	}
	return false, nil
}
