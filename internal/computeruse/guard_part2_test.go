package computeruse

import (
	"context"
	"errors"
	"github.com/sam/gemini-remote-linux/internal/cua"
	"testing"
)

func TestUnknownDesktopAndScriptsNeedAllowAll(t *testing.T) {
	g, _ := newTestGuard(t)
	enable(t, g)
	if _, err := g.Begin(context.Background(), "c1", "ui_control", nil); !errors.Is(err, ErrScriptScope) {
		t.Fatalf("스크립트는 모든 앱 허용이 필요함: %v", err)
	}
	script := func() error {
		p, err := g.Begin(context.Background(), "c1", "ui_control", nil)
		if err == nil {
			p.Done()
		}
		return err
	}
	screenErr := cua.ErrNoWindowList
	read := g.readScreen
	g.readScreen = func(context.Context) (*cua.Screen, error) { return nil, screenErr }
	if err := typeKey(g, "c1"); !errors.Is(err, ErrNoWindows) {
		t.Fatalf("어느 앱인지 모르면 막아야 함: %v", err)
	}
	if err := g.UpdateSettings(SettingsPatch{AllowAllApps: set(true)}); err != nil {
		t.Fatal(err)
	}
	if err := errors.Join(typeKey(g, "c1"), script()); err != nil || !g.ViewAllowed(context.Background()) {
		t.Fatalf("창을 구분할 수 없는 데스크톱은 모든 앱 허용이면 쓸 수 있어야 함: %v", err)
	}
	// 창을 구분할 수 있는데 잠깐 실패한 것이면, 모든 앱 허용이어도 막는다.
	screenErr = errors.New("hyprctl timeout")
	if err := typeKey(g, "c1"); !errors.Is(err, ErrScreenUnread) {
		t.Fatalf("막을 앱인지 모르면 거절해야 함: %v", err)
	}
	if g.ViewAllowed(context.Background()) {
		t.Fatal("무엇이 보이는지 모르면 화면을 보내면 안 됨")
	}
	g.readScreen = read
	if err := script(); !errors.Is(err, ErrScriptScope) {
		t.Fatalf("막을 앱을 건드릴 수 있는 스크립트는 거절해야 함: %v", err)
	}
}

// 이름으로는 알 수 없는 터미널도 실행 파일이나 분류로 막는다.
func TestTerminalsAreBlockedByDesktopFile(t *testing.T) {
	g, _ := newTestGuard(t)
	dir := g.catalog.dirs[0]
	writeDesktop(t, dir, "com.example.Alpha", "Name=Alpha\nExec=/usr/bin/gnome-terminal --wait\n")
	writeDesktop(t, dir, "com.example.Beta", "Name=Beta\nExec=beta\nCategories=System;TerminalEmulator;\n")
	writeDesktop(t, dir, "com.example.Gamma", "Name=Gamma\nExec=gamma\nCategories=System;\n")
	if err := g.UpdateSettings(SettingsPatch{Enabled: set(true), AllowAllApps: set(true)}); err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{"Alpha", "Beta"} {
		_, err := g.Begin(context.Background(), "c1", "open_app", map[string]any{"AppName": name})
		wantErr(t, err, "run_command")
	}
	for _, app := range g.catalog.List() {
		if app.Name == "Alpha" || app.Name == "Beta" {
			t.Errorf("고를 수 있는 목록에 터미널 %s 가 나옴", app.Name)
		}
	}
	p, err := g.Begin(context.Background(), "c1", "open_app", map[string]any{"AppName": "Gamma"})
	if err != nil {
		t.Fatal(err)
	}
	p.Done()
}

func TestBuiltinBlockNames(t *testing.T) {
	for id, want := range map[string]blockKind{
		"pinentry-gtk-2": blockSecret, "org.kde.polkit-kde-authentication-agent-1": blockSecret,
		"org.gnome.seahorse.application": blockSecret, "footclient": blockTerminal, "org.gnome.terminal": blockTerminal, "gnome-terminal-server": blockTerminal,
		"lxterminal": blockTerminal, "steam": blockNone, "dev.warp.warp": blockTerminal,
		"gemini-ui": blockSelf, "chromium": blockNone, "scenario": blockNone, "footnotes": blockNone, "kittycad": blockNone,
	} {
		if got := builtinBlock(App{ID: id}); got != want {
			t.Errorf("builtinBlock(%q) = %d, want %d", id, got, want)
		}
	}
}
