#![allow(unused_imports)]
//! 어디서나 부르는 작은 창. 단축키를 누르면 화면 위쪽에 입력칸이 뜨고, 적은 일을 Gemini가 이 컴퓨터로 한다.
//!
//! 앱 창과 따로 도는 프로그램이다(`gemini-ui --ask`). 쉴 때는 화면에 아무것도 없다.
//! 막고 멈추는 일은 데몬의 문지기(`internal/computeruse`)가 한다. 여기서는 보여 주고 답만 전한다.

mod measure;
#[cfg(test)]
pub(crate) mod tests;
mod view;

use std::fs::File;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use iced::futures::{SinkExt, Stream};
use iced::keyboard::{self, Key, Modifiers, key};
use iced::widget::Space;
use iced::window::Id;
use iced::{Color, Element, Subscription, Task, event, mouse, task};
use iced_exwlshell::daemon;
use iced_exwlshell::reexport::{Anchor, KeyboardInteractivity, Layer, LayerSize, Margin, NewLayerShellSettings};
use iced_exwlshell::settings::{ExWlSettings, LayerShellSettings, StartMode};
use iced_exwlshell::to_exwlshell_message;

use crate::computer_use::{MENTION, Prompt, action_label, mentions_computer_use};
use crate::hotkey::{self, Combo, Keys};
use crate::i18n::{LanguagePref, Locale, t};
use crate::ipc::{
    self, BardModeOption, ChatStreamChunk, ChatStreamRequest, ComputerUseState, ModelsResponse, RemoteEvent,
    RemoteStatusSnapshot, StreamEvent, UIPreferences,
};
use crate::theme::{AppTheme, ThemeMode, font_regular};

/// 창의 이름. 데몬이 이 이름으로 우리 창을 알아보고 Gemini가 못 누르게 막는다
/// (`internal/cua/windows.go`의 `QuickBarNamespace`와 같아야 한다).
mod part_2;
#[allow(unused_imports)]
pub use part_2::*;
mod part_3;
#[allow(unused_imports)]
pub use part_3::*;

pub(super) const NAMESPACE: &str = "gemini-quick";
pub(super) const INPUT: &str = "quick-ask";
/// 물음이 뜨고 이만큼은 허락을 받지 않는다. 뜨기 전에 누르던 것이 허락이 되면 안 된다.
pub(super) const SETTLE: Duration = Duration::from_millis(400);
/// 데몬이 띄운 것은 보일 것이 없어지고 이만큼 뒤에 끝난다.
pub(super) const LINGER: Duration = Duration::from_secs(30);
/// 작은 창을 켜는 까닭.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ask {
    /// 단축키. 부르거나, 넣거나, 하던 일을 멈춘다.
    Toggle,
    /// 설정을 연 채로 부른다.
    Settings,
    /// 멈추기 단축키. 하던 일을 멈추고 창을 거둔다. 아무것도 띄우지 않는다.
    Stop,
    /// 데몬이 부른다. 물음과 진행 상황만 보여 준다.
    Watch,
}
/// 지금 화면에 있는 것.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shape {
    /// 입력칸과 그 아래 판.
    Bar,
    /// 일하는 동안의 가는 띠.
    Strip,
    /// 앱 허락 물음.
    Card,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Page {
    Main,
    Model,
    Shortcut,
}
#[to_exwlshell_message]
#[derive(Debug, Clone)]
pub(crate) enum Msg {
    Call(Ask),
    Typed(String),
    Submit,
    /// 마우스가 창 위에 있는지. 설정 단추는 이때만 보인다.
    Over(bool),
    Clicked(Id),
    Escape(Id),
    Key(key::Physical, Modifiers),
    Focus,
    /// 입력칸을 잡은 뒤 한 번 더 그리게 하는 빈 메시지. 그래야 한글 입력기가 켜진다.
    Focused,
    Remote(RemoteEvent),
    Prefs(Result<UIPreferences, String>),
    /// `ask`가 있으면 모델을 알아낸 뒤 보내려던 글이다.
    Models { ask: Option<String>, result: Result<ModelsResponse, String> },
    Stream(u64, StreamEvent),
    State(Result<Box<ComputerUseState>, String>),
    /// 켜고 나서 쓰던 글을 보낸다.
    EnabledThenSend(Result<Box<ComputerUseState>, String>),
    Settled(String),
    Quit(u64),
    Open(Option<Page>),
    Back,
    Fast(bool),
    Plan(bool),
    AllowAll(bool),
    Confirm(bool),
    Model(String),
    Level(i32),
    Modifier(u32),
    StopKey(bool),
    Keys(Keys),
    SaveKeys,
    KeysSaved(Result<Keys, String>),
    Answer(&'static str),
    Control(&'static str),
    Stop,
    Copy,
    CopyCommand,
    Dismiss,
    OpenApp,
}
/// 이 창에서 시킨 일.
pub(super) struct Run {
    pub(super) handle: task::Handle,
    pub(super) request: String,
    pub(super) text: String,
    pub(super) fast: bool,
}
pub(super) struct Answer {
    pub(super) text: String,
    pub(super) failed: bool,
    pub(super) copied: bool,
}
/// 이어서 시킬 때 쓰는 대화 번호. 빠른 모드에는 없다.
#[derive(Default)]
pub(super) struct Talk {
    pub(super) conversation: String,
    pub(super) request: String,
    pub(super) response: String,
}
pub(super) struct Surface {
    pub(super) id: Id,
    pub(super) shape: Shape,
    pub(super) size: (u32, u32),
    pub(super) held: bool,
}
pub(super) struct Quick {
    pub(super) loc: Locale,
    pub(super) palette: AppTheme,
    pub(super) prefs: UIPreferences,
    pub(super) models: Vec<BardModeOption>,
    pub(super) status: RemoteStatusSnapshot,
    pub(super) connected: bool,
    /// 마지막으로 본 동작. 동작 사이에 글이 깜빡이지 않게 남겨 둔다.
    pub(super) doing: Option<&'static str>,

    pub(super) surface: Option<Surface>,
    /// 사용자가 부른 입력칸이 떠 있다.
    pub(super) open: bool,
    /// 입력칸이 키보드를 쥐고 있다.
    pub(super) held: bool,
    pub(super) over: bool,
    /// 사용자가 한 번이라도 불렀다. 다음에 바로 뜨도록 남아 있는다.
    pub(super) resident: bool,
    pub(super) quiet: u64,

    pub(super) input: String,
    pub(super) page: Option<Page>,
    pub(super) confirm: Option<Prompt>,
    /// 누를 수 있게 된 물음의 번호.
    pub(super) settled: Option<String>,
    /// 설정을 바꾸지 못했을 때의 까닭.
    pub(super) trouble: Option<String>,

    pub(super) seq: u64,
    pub(super) run: Option<Run>,
    /// 답을 이미 받은 조작. 데몬이 끝났다고 알리기 전이라도 띠를 거둔다.
    pub(super) finished: Option<String>,
    pub(super) answer: Option<Answer>,
    pub(super) talk: Talk,

    pub(super) keys: Keys,
    pub(super) draft: Combo,
    /// 멈추기 단축키도 걸지 사용자가 고른 것. 안 골랐으면 `stop_key`가 정한다.
    pub(super) stop_choice: Option<bool>,
    /// 빠른 모드 연결을 미리 열라고 데몬에 알렸다. 부탁을 보내거나 창을 닫으면 끝난다.
    pub(super) warmed: bool,
}
pub(super) fn later(after: Duration, message: Msg) -> Task<Msg> {
    // 타이머는 돌기 시작할 때 만든다.
    Task::perform(async move { tokio::time::sleep(after).await }, move |()| message.clone())
}
