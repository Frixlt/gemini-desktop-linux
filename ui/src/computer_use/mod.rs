#![allow(unused_imports)]
//! "컴퓨터 사용" 화면: 켜기 확인, 앱 허락 카드, 제어 막대, 설정 카드.
//!
//! 실제로 막고 멈추는 일은 데몬의 문지기(`internal/computeruse`)가 한다. 여기서는 보여 주고 답만 전한다.

use iced::widget::{button, column, container, mouse_area, row, scrollable, space, stack, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Fill, Length, Shadow, Task, Vector};

use crate::i18n::{Locale, t};
use crate::icons::Icon;
use crate::ipc::{self, ComputerUseApp, ComputerUseState, RemoteStatusSnapshot};
use crate::theme::{font_medium, font_semibold};
use crate::{App, ComposerMode, Message, ghost_btn_style};

/// 공식 앱이 질문 글 안에서 알아보는 멘션 이름.
mod part_2;
#[allow(unused_imports)]
pub use part_2::*;
mod part_3;
#[allow(unused_imports)]
pub use part_3::*;
mod part_4;
#[allow(unused_imports)]
pub use part_4::*;

pub(crate) const MENTION: &str = "Computer Use";
/// 사용자가 답하기 전에는 아무 일도 하지 않는 확인 창.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Prompt {
    /// 컴퓨터 사용 켜기. `send`면 켠 뒤 쓰던 글을 바로 보낸다.
    Enable { send: bool },
    /// 앱마다 묻지 않고 모두 허용.
    AllowAll,
    /// 실시간 API로 빠르게 처리하기.
    FastMode,
    /// 빠른 모드에서 계획을 먼저 세우고 이름으로 누르기.
    FastPlan,
    /// 크롬 확장으로 웹 페이지를 읽고 누르기.
    Chrome,
}
impl Prompt {
    /// 제목, 설명, 예, 아니요.
    pub(crate) fn texts(self) -> [&'static str; 4] {
        match self {
            Self::Enable { .. } => [
                "Enable computer use?",
                "This allows Gemini to view your screen and take actions using your mouse and keyboard. It asks first for each app. You can turn this off anytime in Settings.",
                "Enable",
                "No thanks",
            ],
            Self::AllowAll => [
                "Allow all apps without asking?",
                "Gemini will use any app right away without asking. Password apps, terminals, this app, and apps you blocked stay off limits. On desktops other than Hyprland, windows can’t be told apart, so those apps can’t be blocked either.",
                "Allow",
                "Deny",
            ],
            Self::FastMode => [
                "Turn on fast mode (experimental)?",
                "Tasks run on Google’s real-time API instead of a Gemini chat, which is much faster. It uses the credits or money on your API key. Each request stands alone: it does not know earlier messages and is not saved to your Gemini chats. With a free key, Google uses the screens you send to improve its products. You are still asked before each app is used.",
                "Enable",
                "No thanks",
            ],
            Self::FastPlan => [
                "Turn on plan mode (experimental)?",
                "Gemini plans first, then finds buttons by name and presses them in one go, which is faster. In apps that don’t share their button names, such as Chrome, it switches to regular fast mode and carries on. Your PC settings are not changed.",
                "Enable",
                "No thanks",
            ],
            Self::Chrome => [
                "Turn on Chrome control (experimental)?",
                "Gemini opens a new tab in your Chrome and reads and clicks web pages. It can use sites you are signed in to without asking, and the page content is sent to Google. It does not touch tabs you already have open and never enters passwords or card numbers. You can stop it at any time.",
                "Enable",
                "No thanks",
            ],
        }
    }

    /// 예를 눌렀을 때 바꿀 설정.
    pub(crate) fn patch(self) -> serde_json::Value {
        match self {
            Self::Enable { .. } => serde_json::json!({"enabled": true}),
            Self::AllowAll => serde_json::json!({"allow_all_apps": true}),
            Self::FastMode => serde_json::json!({"fast_mode": true}),
            Self::FastPlan => serde_json::json!({"fast_plan": true}),
            Self::Chrome => serde_json::json!({"chrome": true}),
        }
    }
}
impl ComputerUseState {
    /// Google이 열지 않아서 못 쓰는 이유.
    pub(super) fn closed_reason(&self) -> Option<&'static str> {
        match self.eligibility.as_str() {
            "no" => Some("Google hasn’t made computer use available to this account yet"),
            "language" => Some(
                "Google currently offers computer use in English only. Set locale to en-US in ~/.config/gemini-remote/config.json and restart the daemon.",
            ),
            _ => None,
        }
    }

    /// 빠른 모드로 보낼 수 있는지. 키가 없으면 보통 방식으로 보낸다.
    pub(crate) fn fast_ready(&self) -> bool {
        self.enabled && self.fast_mode && self.live.has_key
    }

    /// 계획 모드 스위치 밑에 붙는 설명.
    pub(crate) fn plan_note(&self) -> &'static str {
        if self.fast_plan && self.plan_unready {
            "Button names cannot be read on this PC, so it works like normal fast mode"
        } else {
            "Plans first, then presses buttons by name in one go, which is faster"
        }
    }

    /// 누군가 PC의 접근성 기능을 켜 두면 크롬이 느려지는데 까닭을 알기 어렵다. 이 앱은 켜지 않고 알리기만 한다.
    pub(crate) fn slow_pc_warning(&self) -> Option<&'static str> {
        (self.enabled && self.a11y_on).then_some(
            "Your PC’s accessibility features are on, which can slow down apps like Chrome. This app did not turn them on. If you don’t use a screen reader, turn them off in your PC settings",
        )
    }

    /// 이번 달 빠른 모드 사용량.
    pub(crate) fn live_usage(&self, loc: Locale) -> String {
        t(loc, "About ${usd} this month · {runs} runs (with a paid key)")
            .replace("{usd}", &format!("{:.2}", self.live.usd))
            .replace("{runs}", &self.live.runs.to_string())
    }
}
impl RemoteStatusSnapshot {
    /// 보통 방식의 컴퓨터 사용을 쓸 수 없는 이유. 없으면 바로 쓸 수 있다.
    pub(crate) fn computer_use_blocker(&self) -> Option<&'static str> {
        self.computer_use
            .closed_reason()
            .or_else(|| (!self.remote_enabled).then_some("Turn on remote control for this PC in Settings first"))
    }
}
/// 로그에 찍혀도 내용이 보이지 않는 글(API 키).
#[derive(Clone, Default)]
pub(crate) struct Secret(pub(super) String);
impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("***")
    }
}
/// 설정에서 넣는 키 두 가지.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Key {
    /// 빠른 모드의 Gemini API 키.
    Live,
    /// 크롬 확장이 묻지 않고 받아 주는 열쇠.
    Chrome,
}
impl Key {
    pub(super) fn path(self) -> &'static str {
        match self {
            Self::Live => "/v1/computer-use/live-key",
            Self::Chrome => "/v1/computer-use/chrome-key",
        }
    }
}
/// 키를 넣는 칸 하나.
#[derive(Debug, Default)]
pub(crate) struct KeyField {
    pub(crate) input: Secret,
    pub(crate) error: Option<String>,
}
pub(super) const EXTENSION_URL: &str = "https://chromewebstore.google.com/detail/playwright-extension/mmlmfjhmonkocbjadbfplnigmagldckm";
pub(super) const NODE_URL: &str = "https://nodejs.org/";
pub(super) const KEY_URL: &str = "https://aistudio.google.com/apikey";
pub(super) const CREDIT_URL: &str = "https://aistudio.google.com/billing";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AppList {
    Allowed,
    Blocked,
}
#[derive(Debug, Default)]
pub(crate) struct UiState {
    /// 입력창에 붙인 "컴퓨터 사용" 칩.
    pub(crate) attached: bool,
    pub(crate) prompt: Option<Prompt>,
    pub(crate) risks_open: bool,
    pub(crate) picker: Option<AppList>,
    pub(crate) picker_query: String,
    pub(crate) apps: Vec<ComputerUseApp>,
    pub(crate) busy: bool,
    pub(crate) live_key: KeyField,
    pub(crate) chrome_key: KeyField,
}
impl UiState {
    pub(super) fn key_field(&mut self, key: Key) -> &mut KeyField {
        match key {
            Key::Live => &mut self.live_key,
            Key::Chrome => &mut self.chrome_key,
        }
    }
}
#[derive(Debug, Clone)]
pub(crate) enum Msg {
    /// + 메뉴나 @ 목록에서 고름.
    Pick,
    Detach,
    ConfirmPrompt,
    ClosePrompt,
    ToggleEnabled,
    ToggleAllowAll,
    ToggleFastMode,
    ToggleFastPlan,
    ToggleChrome,
    KeyInput(Key, Secret),
    SaveKey(Key),
    ClearKey(Key),
    KeyDone(Key, Result<Box<ComputerUseState>, String>),
    OpenUrl(&'static str),
    /// 어디서나 부르는 작은 창을 설정이 열린 채로 띄운다.
    OpenQuick,
    ToggleRisks,
    OpenPicker(AppList),
    AppsLoaded(Result<Vec<ComputerUseApp>, String>),
    PickerQuery(String),
    /// 앱 목록에서의 순서로 가리켜, 그릴 때마다 이름을 복사하지 않는다.
    AddApp(AppList, usize),
    RemoveApp(AppList, usize),
    Answer(&'static str),
    Control(&'static str),
    Done { then_send: bool, result: Result<Box<ComputerUseState>, String> },
}
/// 글 안에 컴퓨터 사용 멘션이 있는지 본다(공식 앱과 같은 이름들).
pub(crate) fn mentions_computer_use(prompt: &str) -> bool {
    let lower = prompt.to_lowercase();
    ["@computer use", "@computer control", "@cua_computer_control", "@컴퓨터 사용"]
        .iter()
        .any(|m| lower.contains(m))
}
/// 지금 하는 동작을 짧은 말로 바꾼다.
pub(crate) fn action_label(tool: &str) -> Option<&'static str> {
    Some(match tool {
        "click" | "click_element" => "Clicking…",
        "double_click" | "triple_click" => "Double-clicking…",
        "right_click" => "Right-clicking…",
        "drag_and_drop" => "Dragging…",
        "move" => "Moving cursor…",
        "scroll" => "Scrolling…",
        "type" | "press_key" | "hotkey" => "Typing…",
        "open_app" => "Opening app…",
        "take_screenshot" | "read_screen" | "read_som" => "Looking at the screen…",
        "wait" => "Waiting…",
        "computer_actions" => "Performing several actions…",
        "web_actions" => "Working in Chrome…",
        _ => return None,
    })
}
pub(crate) fn request_text(kind: &str) -> &'static str {
    match kind {
        "password_field" | "sign_in" => "Password required. Click Take control to enter it yourself.",
        "two_factor" => "A verification code is required. Click Take control to enter it.",
        "captcha" => "This step checks that you are human. Click Take control to solve it.",
        "payment_or_legal" => "This is a payment or legal step. Click Take control to review it yourself.",
        _ => "You need to do this step yourself. Click Take control.",
    }
}
pub(crate) const RISKS: [&str; 4] = [
    "Gemini is designed to ask before taking sensitive actions, but it may make mistakes.",
    "To complete tasks, Gemini may share sensitive details like your name, files, and location with apps.",
    "While it works, pictures of your whole screen are sent to Google.",
    "Actions inside apps, such as file edits or deletions, may not be undoable.",
];
