package cua

import (
	"strings"
	"testing"
)

func TestIsGranularToolCoversAll25OfficialTools(t *testing.T) {
	official := []string{
		"click", "double_click", "triple_click", "right_click", "middle_click",
		"mouse_down", "mouse_up", "move", "drag_and_drop", "scroll",
		"type", "press_key", "key_down", "key_up", "hotkey",
		"wait", "take_screenshot", "open_app", "read_screen", "read_som",
		"click_element", "get_clipboard", "set_clipboard", "run_applescript", "run_script",
	}
	for _, name := range official {
		if !IsGranularTool(name) {
			t.Fatalf("missing official granular CUA tool: %s", name)
		}
	}
	if IsGranularTool("run_command") || IsGranularTool("ui_control") {
		t.Fatal("non-target tool was mistakenly classified as granular CUA")
	}
}

func TestBuildGranularActionScriptSecurityAndMapping(t *testing.T) {
	// 1) Normalized coordinate click mapping
	code, err := BuildGranularActionScript("double_click", map[string]any{"x": 500, "y": 250})
	if err != nil {
		t.Fatalf("double_click generation failed: %v", err)
	}
	if !strings.Contains(code, "norm_to_abs(500, 250)") || !strings.Contains(code, "double_click(_ax, _ay)") {
		t.Fatalf("unexpected code: %s", code)
	}

	// 2) drag_and_drop mapping
	code, err = BuildGranularActionScript("drag_and_drop", map[string]any{
		"start_x": 100, "start_y": 200, "end_x": 800, "end_y": 900,
	})
	if err != nil || !strings.Contains(code, "drag_to(_ex, _ey, start_x=_sx, start_y=_sy)") {
		t.Fatalf("drag_and_drop generation failed: code=%q err=%v", code, err)
	}

	// 3) Safe quoting for type + press_enter (prevents injection)
	code, err = BuildGranularActionScript("type", map[string]any{
		"text":        `hello"); import os; os.system("id")`,
		"press_enter": true,
	})
	if err != nil {
		t.Fatalf("type generation failed: %v", err)
	}
	if !strings.Contains(code, `press_key("Return")`) || strings.Count(code, "\n") != 2 {
		t.Fatalf("type code line count/escaping check failed: %q", code)
	}

	// 4) Block leading '-' keys/shortcuts
	if _, err := BuildGranularActionScript("press_key", map[string]any{"key": "-M"}); err == nil {
		t.Fatal("leading '-' key argument should be blocked")
	}
	if _, err := BuildGranularActionScript("hotkey", map[string]any{"keys": []any{"Ctrl", "-k"}}); err == nil {
		t.Fatal("leading '-' hotkey token should be blocked")
	}

	// 5) Scroll direction validation
	code, err = BuildGranularActionScript("scroll", map[string]any{
		"x": 500, "y": 500, "direction": "down", "magnitude_in_wheel_clicks": 5,
	})
	if err != nil || !strings.Contains(code, "scroll(dx=0, dy=5, x=_ax, y=_ay)") {
		t.Fatalf("scroll generation failed: code=%q err=%v", code, err)
	}
	if _, err := BuildGranularActionScript("scroll", map[string]any{"x": 10, "y": 10, "direction": "diagonal"}); err == nil {
		t.Fatal("invalid scroll direction should be blocked")
	}

	// 6) Helpful error for macOS-only tools
	if _, err := BuildGranularActionScript("run_applescript", map[string]any{"Script": "tell app"}); err == nil {
		t.Fatal("run_applescript should return an unsupported-on-Linux error")
	}
	if _, err := BuildGranularActionScript("run_script", map[string]any{"Script": "return 1;"}); err == nil {
		t.Fatal("run_script should return an unsupported-on-Linux error")
	}

	// 7) click_element looks up the SoM cache and generates click coordinates
	somMu.Lock()
	lastSOMList = []SOMElement{{Index: 2, Role: "push button", Name: "OK", X: 100, Y: 200, Width: 80, Height: 40}}
	somMu.Unlock()
	code, err = BuildGranularActionScript("click_element", map[string]any{"ElementIndex": 2})
	if err != nil || strings.TrimSpace(code) != "click(140, 220)" {
		t.Fatalf("click_element center coordinate mismatch: code=%q err=%v", code, err)
	}
}
