#![allow(unused_imports)]
use super::*;

use iced::widget::{button, column, container, mouse_area, row, scrollable, space, stack, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Fill, Length, Shadow, Task, Vector};

use crate::i18n::{Locale, t};
use crate::icons::Icon;
use crate::ipc::{self, ComputerUseApp, ComputerUseState, RemoteStatusSnapshot};
use crate::theme::{font_medium, font_semibold};
use crate::{App, ComposerMode, Message, ghost_btn_style};

/// 공식 앱이 질문 글 안에서 알아보는 멘션 이름.
#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::text_editor;
    use serde_json::json;

    pub(super) fn app(state: serde_json::Value) -> App {
        let (mut app, _) = App::new(true);
        app.remote_status = serde_json::from_value(json!({
            "device_id": "dev-a", "device_name": "pc", "remote_enabled": true, "computer_use": state
        }))
        .expect("상태");
        app
    }

    pub(super) fn send(app: &mut App, body: &str) {
        app.composer = text_editor::Content::with_text(body);
        let _ = app.update(Message::SendPrompt);
    }

    #[test]
    pub(super) fn 꺼져_있으면_보내기_전에_묻고_글을_남긴다() {
        let mut app = app(json!({"enabled": false}));
        send(&mut app, "@Computer Use 계산기 열어줘");
        assert_eq!(app.computer_use.prompt, Some(Prompt::Enable { send: true }));
        assert!(app.messages.is_empty());
        assert!(app.composer.text().contains("계산기 열어줘"));

        // 아니요: 아무것도 바뀌지 않는다.
        let _ = app.update(Message::ComputerUse(Msg::ClosePrompt));
        assert!(app.messages.is_empty() && !app.remote_status.computer_use.enabled);

        // 사용 설정: 켜진 뒤 쓰던 글을 보낸다.
        send(&mut app, "@Computer Use 계산기 열어줘");
        let _ = app.update(Message::ComputerUse(Msg::ConfirmPrompt));
        assert!(app.messages.is_empty(), "데몬이 켜졌다고 답하기 전에 보내면 안 됨");
        let state = serde_json::from_value(json!({"enabled": true, "eligibility": "yes"})).expect("상태");
        let _ = app.update(Message::ComputerUse(Msg::Done { then_send: true, result: Ok(state) }));
        assert_eq!(app.messages[0].raw_text, "@Computer Use 계산기 열어줘");
        assert!(app.composer_mode == ComposerMode::Task);
    }

    #[test]
    pub(super) fn 칩을_붙이면_멘션을_넣어_이_컴퓨터로_보낸다() {
        let mut app = app(json!({"enabled": true, "eligibility": "yes"}));
        app.selected_device_id = Some("dev-b".into());
        let _ = app.update(Message::ComputerUse(Msg::Pick));
        assert!(app.computer_use.attached);
        send(&mut app, "계산기 열어줘");
        assert_eq!(app.messages[0].raw_text, "@Computer Use 계산기 열어줘");
        assert_eq!(app.selected_device_id.as_deref(), Some("dev-a"));
        assert!(!app.computer_use.attached, "칩은 한 번 보내면 떨어진다");
    }

    #[test]
    pub(super) fn 계정에_열리지_않았으면_보내지_않고_알린다() {
        for reason in ["language", "no"] {
            let mut app = app(json!({"enabled": true, "eligibility": reason}));
            send(&mut app, "@computer use 계산기");
            assert!(app.messages.is_empty() && app.toast.is_some(), "{reason}");
        }
        let mut app = app(json!({"enabled": true, "eligibility": "no"}));
        app.toast = None;
        let _ = app.update(Message::ComputerUse(Msg::Pick));
        assert!(!app.computer_use.attached && app.toast.is_some());
    }

    #[test]
    pub(super) fn 평범한_글은_그대로_보낸다() {
        let mut app = app(json!({"enabled": false}));
        send(&mut app, "computer use 가 뭐야?");
        assert_eq!(app.messages[0].raw_text, "computer use 가 뭐야?");
        assert!(app.computer_use.prompt.is_none());
    }

    #[test]
    pub(super) fn 모두_허용은_확인을_거친다() {
        let mut app = app(json!({"enabled": true}));
        let _ = app.update(Message::ComputerUse(Msg::ToggleAllowAll));
        assert_eq!(app.computer_use.prompt, Some(Prompt::AllowAll));
        assert!(!app.computer_use.busy, "확인 전에는 데몬에 보내면 안 됨");
        let _ = app.update(Message::ComputerUse(Msg::ConfirmPrompt));
        assert!(app.computer_use.busy);
    }

    #[test]
    pub(super) fn 화면_글은_모두_번역되어_있다() {
        let source = concat!(include_str!("mod.rs"), "\n", include_str!("part_2.rs"), "\n", include_str!("part_3.rs"));
        let mut seen = 0;
        let mut rest = source;
        while let Some(idx) = rest.find("t(loc, \"") {
            let after = &rest[idx + "t(loc, \"".len()..];
            if let Some(end) = after.find('"') {
                let lit = &after[..end];
                if !lit.starts_with('@') {
                    seen += 1;
                    for loc in [Locale::Ko, Locale::Ja, Locale::Zh, Locale::Ru] {
                        assert_ne!(t(loc, lit), lit, "번역 없음({loc:?}): {lit}");
                    }
                }
                rest = &after[end + 1..];
            } else {
                break;
            }
        }
        assert!(seen > 20, "seen={seen}");
    }

    #[test]
    pub(super) fn 빠른_모드는_켜고_키를_넣은_컴퓨터_사용에만_쓴다() {
        let state = |on: bool, key: bool| json!({"enabled": true, "fast_mode": on, "live": {"has_key": key}});
        let ask = "@Computer Use 계산기 열어줘";
        assert!(app(state(true, true)).runs_fast(ask));
        assert!(!app(state(true, true)).runs_fast("계산기 열어줘"));
        assert!(!app(state(true, false)).runs_fast(ask));
        assert!(!app(state(false, true)).runs_fast(ask));
        assert!(!app(json!({"enabled": false, "fast_mode": true, "live": {"has_key": true}})).runs_fast(ask));
    }

    #[test]
    pub(super) fn 계획_모드는_켤_때마다_묻고_느려질_수_있으면_알린다() {
        let mut app = app(json!({"enabled": true, "fast_mode": true}));
        let _ = app.update(Message::ComputerUse(Msg::ToggleFastPlan));
        assert_eq!(app.computer_use.prompt, Some(Prompt::FastPlan), "실험 기능이라 먼저 묻는다");
        assert!(!app.computer_use.busy, "확인 전에는 데몬에 보내면 안 됨");
        assert_eq!(Prompt::FastPlan.patch(), json!({"fast_plan": true}));

        let state = |v: serde_json::Value| -> ComputerUseState { serde_json::from_value(v).expect("상태") };
        let on = state(json!({"enabled": true, "a11y_on": true}));
        assert!(on.slow_pc_warning().is_some_and(|w| w.contains("slow down")), "빠른 모드가 꺼져 있어도 알린다");
        let plan = state(json!({"enabled": true, "fast_mode": true, "fast_plan": true}));
        assert_eq!(plan.slow_pc_warning(), None);
        assert!(plan.plan_note().contains("in one go"));
        assert!(state(json!({"fast_plan": true, "plan_unready": true})).plan_note().contains("normal fast mode"));
    }

    #[test]
    pub(super) fn 키는_로그에_보이지_않고_저장하면_칸이_빈다() {
        let mut app = app(json!({"enabled": true, "fast_mode": true}));
        let msg = Msg::KeyInput(Key::Live, Secret("AQ.secret".into()));
        assert!(!format!("{msg:?}").contains("secret"));
        let _ = app.update(Message::ComputerUse(msg));
        assert!(!format!("{:?}", app.computer_use).contains("secret"));

        // 틀린 키면 이유를 보이고 쓰던 글은 남긴다.
        let _ = app.update(Message::ComputerUse(Msg::KeyDone(Key::Live, Err("틀림".into()))));
        assert_eq!(app.computer_use.live_key.input.0, "AQ.secret");
        assert_eq!(app.computer_use.live_key.error.as_deref(), Some("틀림"));

        let saved = serde_json::from_value(json!({"enabled": true, "live": {"has_key": true}})).unwrap();
        let _ = app.update(Message::ComputerUse(Msg::SaveKey(Key::Live)));
        assert!(app.computer_use.busy && app.computer_use.live_key.error.is_none());
        let _ = app.update(Message::ComputerUse(Msg::KeyDone(Key::Live, Ok(Box::new(saved)))));
        assert!(app.computer_use.live_key.input.0.is_empty() && app.cu().live.has_key);
    }

    #[test]
    pub(super) fn 크롬_조종은_묻고_켜고_열쇠는_따로_둔다() {
        let mut app = app(json!({"enabled": true, "fast_mode": true}));
        let _ = app.update(Message::ComputerUse(Msg::ToggleChrome));
        assert_eq!(app.computer_use.prompt, Some(Prompt::Chrome), "로그인된 사이트를 쓰므로 먼저 묻는다");
        assert!(!app.computer_use.busy, "확인 전에는 데몬에 보내면 안 됨");
        assert_eq!(Prompt::Chrome.patch(), json!({"chrome": true}));

        let msg = Msg::KeyInput(Key::Chrome, Secret("chrome-secret".into()));
        assert!(!format!("{msg:?}").contains("secret"));
        let _ = app.update(Message::ComputerUse(msg));
        assert!(app.computer_use.live_key.input.0.is_empty(), "API 키 칸과 섞이면 안 됨");
        assert!(!format!("{:?}", app.computer_use).contains("chrome-secret"));
        let _ = app.update(Message::ComputerUse(Msg::KeyDone(Key::Chrome, Err("틀림".into()))));
        assert_eq!(app.computer_use.chrome_key.error.as_deref(), Some("틀림"));
        assert_eq!(app.computer_use.live_key.error, None);
        assert_ne!(Key::Chrome.path(), Key::Live.path());

        // 켜져 있으면 묻지 않고 바로 끈다.
        app.remote_status.computer_use = serde_json::from_value(json!({"enabled": true, "chrome": true})).unwrap();
        app.computer_use.prompt = None;
        let _ = app.update(Message::ComputerUse(Msg::ToggleChrome));
        assert!(app.computer_use.prompt.is_none() && app.computer_use.busy);
    }

    #[test]
    pub(super) fn 빠른_모드는_먼저_묻고_켠다() {
        let mut app = app(json!({"enabled": true}));
        let _ = app.update(Message::ComputerUse(Msg::ToggleFastMode));
        assert_eq!(app.computer_use.prompt, Some(Prompt::FastMode));
        assert!(!app.computer_use.busy);
    }

    #[test]
    pub(super) fn 띠의_중지는_빠른_모드_답변도_멈춘다() {
        for (owner, stops) in [("fast-1a2b", true), ("다른_대화", false)] {
            let mut app = app(json!({"enabled": true, "active": true, "session_id": owner, "control": "gemini"}));
            app.is_streaming = true;
            let _ = app.update(Message::ComputerUse(Msg::Control("stop")));
            assert_eq!(app.is_streaming, !stops, "{owner}");
        }
    }
}
