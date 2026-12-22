package computeruse

import (
	"context"
	"fmt"
	"strconv"
)

// RequestTakeControl은 비밀번호처럼 사람이 해야 하는 일을 부탁하고, 다시 맡길 때까지 기다린다.
func (g *Guard) RequestTakeControl(ctx context.Context, sessionID, kind string) error {
	if sessionID == "" {
		sessionID = "local"
	}
	if !g.cfg.GetComputerUse().Enabled {
		return ErrDisabled
	}
	if err := g.checkSession(sessionID); err != nil {
		return err
	}
	g.update(func() {
		if g.idleTimer != nil {
			g.idleTimer.Stop()
		}
		g.session, g.stoppedReason = sessionID, ""
		if g.control != ControlUser {
			g.control, g.requestKind = ControlRequested, kind
		}
	})
	g.notify("Gemini 컴퓨터 사용", "직접 해야 하는 단계가 있습니다. Gemini 앱에서 '직접 제어'를 눌러 주세요.")
	_, err := g.waitForControl(ctx, sessionID)
	if ctx.Err() != nil {
		g.EndTurn(sessionID)
	}
	return err
}

// ensureAllowed는 앱 허락을 확인하고, 없으면 카드를 띄워 답을 기다린다.
func (g *Guard) ensureAllowed(ctx context.Context, sessionID string, app App) error {
	if err := g.blockedError(app); err != nil {
		return err
	}
	if g.allowed(sessionID, app) {
		return nil
	}
	id, busy := "", false
	g.update(func() {
		if g.pending != nil {
			busy = true
			return
		}
		g.seq++
		id = strconv.FormatUint(g.seq, 10)
		g.pending, g.answer = &ConsentRequest{ID: id, SessionID: sessionID, App: app}, ""
		if g.idleTimer != nil {
			g.idleTimer.Stop()
		}
	})
	if busy {
		return ErrBusy
	}
	g.notify("Gemini 컴퓨터 사용", fmt.Sprintf("Gemini가 %s 앱을 사용하려고 합니다. Gemini 앱에서 허용할지 골라 주세요.", app.Name))

	var answer Decision
	gone := false
	_, err := g.waitUntil(ctx, g.consentTimeout, func() bool {
		gone = g.pending == nil || g.pending.ID != id
		if !gone {
			answer = g.answer
		}
		return gone || answer != ""
	})
	g.update(func() {
		if g.pending != nil && g.pending.ID == id {
			g.pending, g.answer = nil, ""
		}
		if g.session == sessionID {
			g.restartIdleLocked()
		}
		allow := map[Decision]map[string]map[string]bool{AllowOnce: g.onceAllowed, AllowChat: g.chatAllowed}[answer]
		if allow != nil && !gone {
			if allow[sessionID] == nil {
				allow[sessionID] = make(map[string]bool)
			}
			allow[sessionID][app.ID] = true
		}
	})
	switch {
	case err != nil:
		return err
	case gone: // 멈췄거나 설정에서 껐다
		if err := g.checkSession(sessionID); err != nil {
			return err
		}
		return ErrDisabled
	case answer == "":
		return ErrNoAnswer
	case answer == Deny:
		return fmt.Errorf("USER_CONSENT_DENIED: the user did not allow computer use with %s. Do not retry or use another way to reach this app", app.Name)
	}
	return nil
}
