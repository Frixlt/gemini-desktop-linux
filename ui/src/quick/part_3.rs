#![allow(unused_imports)]
use super::*;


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
impl Quick {
    pub(super) fn remote(&mut self, event: RemoteEvent) -> Task<Msg> {
        match event {
            RemoteEvent::Status(snapshot) => {
                self.connected = true;
                self.status = snapshot;
                self.doing = action_label(&self.status.current_tool).or(self.doing);
                let state = std::mem::take(&mut self.status.computer_use);
                let seen = self.new_state(state);
                // 처음 뜰 때는 상태를 받은 뒤에야 빠른 모드인지 안다.
                Task::batch([seen, self.keep_warm()])
            }
            RemoteEvent::Tool(tool) => {
                if matches!(tool.phase.as_str(), "started" | "start") {
                    self.doing = action_label(&tool.tool_name).or(self.doing);
                }
                Task::none()
            }
            RemoteEvent::Connected | RemoteEvent::Disconnected => Task::none(),
        }
    }
    pub(super) fn react(&mut self, message: Msg) -> Task<Msg> {
        match message {
            Msg::Call(ask) => {
                match ask {
                    Ask::Watch => return Task::none(),
                    Ask::Stop => return if self.working() { self.stop() } else { self.dismiss() },
                    Ask::Toggle | Ask::Settings => {}
                }
                self.resident = true;
                if self.working() {
                    return self.stop();
                }
                if let Some(exe) = replaced() {
                    // 앱이 새 판으로 바뀌었다. 새 판으로 다시 뜬다.
                    let arg = if ask == Ask::Settings { "--ask-settings" } else { "--ask" };
                    let _ = Command::new(exe).arg(arg).exec();
                }
                match ask {
                    Ask::Settings => self.summon(Some(Page::Main)),
                    _ if self.open && self.held => self.dismiss(),
                    _ => self.summon(None),
                }
            }
            Msg::Typed(text) => {
                self.input = text;
                Task::none()
            }
            Msg::Submit => self.submit(),
            Msg::Over(over) => {
                self.over = over;
                Task::none()
            }
            Msg::Clicked(id) => {
                let on_bar = self.surface.as_ref().is_some_and(|s| s.id == id && s.shape == Shape::Bar);
                self.held |= on_bar && self.open;
                self.keep_warm()
            }
            Msg::Escape(id) => {
                if !self.surface.as_ref().is_some_and(|s| s.id == id && s.shape == Shape::Bar) {
                    Task::none()
                } else if self.confirm.is_some() {
                    self.confirm = None;
                    focus()
                } else if self.page.is_some() {
                    self.react(Msg::Back)
                } else {
                    self.dismiss()
                }
            }
            Msg::Key(physical, modifiers) => {
                if self.page != Some(Page::Shortcut) || self.confirm.is_some() || !self.keys.settable {
                    return Task::none();
                }
                if physical == key::Physical::Code(key::Code::Enter) {
                    return self.react(Msg::SaveKeys);
                }
                if let Some(name) = hotkey::key_name(physical) {
                    self.trouble = None;
                    self.draft.key = name;
                    let held = hotkey::held(modifiers);
                    if held != 0 {
                        self.draft.mods = held;
                    }
                }
                Task::none()
            }
            Msg::Focus => {
                if self.held && self.page.is_none_or(|p| p == Page::Main) && self.confirm.is_none() {
                    iced::widget::operation::focus(INPUT).chain(Task::done(Msg::Focused))
                } else {
                    Task::none()
                }
            }
            Msg::Remote(event) => self.remote(event),
            Msg::Prefs(Ok(prefs)) => {
                self.loc = LanguagePref::from_str(&prefs.language).resolve();
                let mode = ThemeMode::from_str(&prefs.theme_mode);
                if mode != ThemeMode::from_str(&self.prefs.theme_mode) {
                    self.palette = AppTheme::load_with_mode(mode, false);
                }
                self.prefs = prefs;
                Task::none()
            }
            Msg::Prefs(Err(error)) => {
                self.trouble = Some(error);
                Task::none()
            }
            Msg::Models { ask, result } => {
                if let Ok(found) = result {
                    self.models = found.models;
                }
                // 모델을 몰라도 보낼 수는 있다. 서버가 기본 모델을 쓴다.
                match ask {
                    Some(request) if !self.working() => self.start(request),
                    _ => Task::none(),
                }
            }
            Msg::Stream(seq, event) => {
                if seq == self.seq { self.streamed(event) } else { Task::none() }
            }
            Msg::State(Ok(state)) => self.new_state(state),
            Msg::State(Err(error)) => {
                self.trouble = Some(error);
                Task::none()
            }
            Msg::EnabledThenSend(Ok(state)) => {
                let seen = self.new_state(state);
                Task::batch([seen, if self.cu().enabled { self.submit() } else { Task::none() }])
            }
            Msg::EnabledThenSend(Err(error)) => self.fail(&error),
            Msg::Settled(id) => {
                if self.cu().pending.as_ref().is_some_and(|p| p.id == id) {
                    self.settled = Some(id);
                }
                Task::none()
            }
            Msg::Quit(quiet) => {
                if quiet == self.quiet && self.surface.is_none() && !self.resident {
                    iced::exit()
                } else {
                    Task::none()
                }
            }
            Msg::Open(page) => self.go(page),
            Msg::Back => self.go(match self.page {
                Some(Page::Model | Page::Shortcut) => Some(Page::Main),
                _ => None,
            }),
            Msg::Fast(on) => {
                // 이번 달에 이미 써 봤으면 같은 설명을 또 하지 않는다.
                if on && self.cu().live.runs == 0 {
                    self.confirm = Some(Prompt::FastMode);
                    return Task::none();
                }
                self.patch(serde_json::json!({ "fast_mode": on }))
            }
            Msg::Plan(on) => {
                // 실험 기능이라 켤 때마다 알리고 묻는다.
                if on {
                    self.confirm = Some(Prompt::FastPlan);
                    return Task::none();
                }
                self.patch(serde_json::json!({ "fast_plan": false }))
            }
            Msg::AllowAll(on) => {
                if on {
                    self.confirm = Some(Prompt::AllowAll);
                    return Task::none();
                }
                self.patch(serde_json::json!({ "allow_all_apps": false }))
            }
            Msg::Confirm(yes) => match self.confirm.take() {
                Some(prompt) if yes => {
                    let send = matches!(prompt, Prompt::Enable { send: true });
                    let done = if send { Msg::EnabledThenSend } else { Msg::State };
                    Task::batch([Task::perform(ipc::patch_computer_use(prompt.patch()), done), focus()])
                }
                _ => focus(),
            },
            Msg::Model(id) => {
                self.prefs.quick_model_id.clone_from(&id);
                save_prefs(serde_json::json!({ "quick_model_id": id }))
            }
            Msg::Level(level) => {
                self.prefs.quick_thinking_level = Some(level);
                save_prefs(serde_json::json!({ "quick_thinking_level": level }))
            }
            Msg::Modifier(bit) => {
                self.trouble = None;
                self.draft.mods ^= bit;
                Task::none()
            }
            Msg::StopKey(on) => {
                self.trouble = None;
                self.stop_choice = Some(on);
                Task::none()
            }
            Msg::Keys(keys) => {
                if let Some(ours) = &keys.ours {
                    self.draft.clone_from(ours);
                }
                self.keys = keys;
                Task::none()
            }
            Msg::SaveKeys => {
                let (Some((open, stop)), Some((exe, _))) = (self.new_keys(), exe()) else {
                    return Task::none();
                };
                Task::perform(hotkey::save(open, stop, exe), Msg::KeysSaved)
            }
            Msg::KeysSaved(Ok(keys)) => {
                self.keys = keys;
                self.react(Msg::Back)
            }
            Msg::KeysSaved(Err(error)) => {
                self.trouble = Some(format!("{} ({error})", t(self.loc, "Couldn't save the shortcut")));
                Task::none()
            }
            Msg::Answer(decision) => {
                let Some(pending) = &self.cu().pending else {
                    return Task::none();
                };
                let (id, settled) = (pending.id.clone(), self.settled.as_ref() == Some(&pending.id));
                if decision != "deny" && !settled {
                    return Task::none();
                }
                Task::perform(ipc::answer_computer_use(id, decision), Msg::State)
            }
            Msg::Control(action) => Task::perform(ipc::control_computer_use(action), Msg::State),
            Msg::Stop => self.stop(),
            Msg::Copy => match &mut self.answer {
                Some(answer) => {
                    answer.copied = true;
                    iced::clipboard::write(answer.text.clone())
                }
                None => Task::none(),
            },
            Msg::CopyCommand => iced::clipboard::write(command_line()),
            Msg::Dismiss => self.dismiss(),
            Msg::OpenApp => {
                open_app("--settings");
                self.dismiss()
            }
            // `Focused`와, 매크로가 더한 메시지(런타임이 가로챈다).
            _ => Task::none(),
        }
    }
}
pub(super) fn focus() -> Task<Msg> {
    // 표면이 그려진 뒤에 잡아야 한다. 느린 첫 그림에 대비해 한 번 더 잡는다.
    Task::batch([later(Duration::from_millis(60), Msg::Focus), later(Duration::from_millis(300), Msg::Focus)])
}
pub(super) fn load_prefs() -> Task<Msg> {
    Task::perform(ipc::get_preferences(), Msg::Prefs)
}
pub(super) fn save_prefs(patch: serde_json::Value) -> Task<Msg> {
    Task::perform(ipc::save_preferences(patch), Msg::Prefs)
}
pub(super) fn load_models(ask: Option<String>) -> Task<Msg> {
    Task::perform(ipc::list_models(), move |result| Msg::Models { ask: ask.clone(), result })
}
/// 답에서 굵은 글씨 같은 꾸밈 표시를 뺀다. 작은 창은 글만 보여 준다.
pub(super) fn plain(markdown: &str) -> String {
    let lines: Vec<_> = markdown
        .trim()
        .lines()
        .map(|line| {
            let line = line.trim_end();
            let bare = line.trim_start_matches('#');
            let line = if bare.len() < line.len() && bare.starts_with(' ') { &bare[1..] } else { line };
            line.replace("**", "").replace('`', "")
        })
        .collect();
    lines.join("\n")
}
/// 지금 도는 프로그램의 자리. 새 판을 깔면 옛 파일은 지워진 것으로 나온다.
pub(super) fn exe() -> Option<(PathBuf, bool)> {
    let path = std::fs::read_link("/proc/self/exe").ok()?;
    match path.to_str().and_then(|p| p.strip_suffix(" (deleted)")) {
        Some(old) => Some((PathBuf::from(old), true)),
        None => Some((path, false)),
    }
}
pub(super) fn replaced() -> Option<PathBuf> {
    exe().filter(|(path, gone)| *gone && path.is_file()).map(|(path, _)| path)
}
/// 다른 데스크톱에서 사용자가 직접 걸 명령.
pub(super) fn command_line() -> String {
    exe().map_or_else(|| "gemini-ui --ask".into(), |(path, _)| format!("{} --ask", path.display()))
}
/// 이 프로그램을 따로 하나 더 띄운다.
pub(crate) fn open_app(arg: &str) {
    let Some((path, _)) = exe() else { return };
    if let Ok(mut child) = Command::new(path).arg(arg).process_group(0).spawn() {
        // 끝난 프로그램이 찌꺼기로 남지 않게 거둔다.
        std::thread::spawn(move || child.wait());
    }
}
pub(super) fn runtime_file(name: &str) -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()).map(|dir| Path::new(&dir).join(name))
}
/// 이미 떠 있는 작은 창에 한마디 전한다. 막 뜨는 중일 수 있어 잠깐 기다려 준다.
pub(super) fn tell(socket: &Path, word: &str) -> bool {
    for _ in 0..20 {
        if let Ok(mut stream) = UnixStream::connect(socket) {
            return stream.write_all(word.as_bytes()).is_ok();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}
pub(super) const TOGGLE: &str = "toggle";
pub(super) const SETTINGS: &str = "settings";
pub(super) const STOP: &str = "stop";
/// 단축키가 보낸 한마디를 듣는다. 이 길로는 부르고 멈추는 것만 되고, 아무것도 허락할 수 없다.
pub(super) fn listen() -> impl Stream<Item = Msg> {
    iced::stream::channel(4, async |mut out: iced::futures::channel::mpsc::Sender<Msg>| {
        let Some(path) = runtime_file("gemini-quick.sock") else { return };
        // 옛 프로그램이 남긴 것이다. 살아 있는 것이 있는지는 켜질 때 자물쇠로 봤다.
        let _ = std::fs::remove_file(&path);
        let Ok(listener) = UnixListener::bind(&path) else { return };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                let mut word = String::new();
                let _ = stream.take(16).read_to_string(&mut word);
                let ask = match word.as_str() {
                    TOGGLE => Ask::Toggle,
                    SETTINGS => Ask::Settings,
                    STOP => Ask::Stop,
                    _ => continue,
                };
                if tx.send(ask).is_err() {
                    return;
                }
            }
        });
        while let Some(ask) = rx.recv().await {
            let _ = out.send(Msg::Call(ask)).await;
        }
    })
}
/// 창 위에 띄우는 기능(layer-shell)이 있는 데스크톱인지. GNOME과 X11에는 없다.
pub(super) fn supported() -> bool {
    let var = |name| std::env::var(name).unwrap_or_default();
    !var("WAYLAND_DISPLAY").is_empty() && !var("XDG_CURRENT_DESKTOP").to_uppercase().contains("GNOME")
}
/// 하던 일을 멈춘다. 작은 창이 떠 있지 않거나 대답이 없어도 되도록 데몬에 바로 말한다.
pub(super) fn stop_now() {
    let running = runtime_file("gemini-quick.lock")
        .and_then(|lock| File::open(lock).ok())
        .is_some_and(|lock| lock.try_lock().is_err());
    if let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() {
        let stop = async { tokio::time::timeout(Duration::from_secs(3), ipc::control_computer_use("stop")).await };
        let _ = rt.block_on(stop); // 하던 일이 없으면 멈출 것도 없다
    }
    // 작은 창은 기다리던 답을 버리고 들어간다.
    if let Some(socket) = runtime_file("gemini-quick.sock").filter(|_| running) {
        tell(&socket, STOP);
    }
}
/// 작은 창을 띄우거나 이미 있는 것을 부른다. 띄울 수 없는 데스크톱이면 `false`.
pub(crate) fn launch(ask: Ask) -> bool {
    if ask == Ask::Stop {
        stop_now();
        return true;
    }
    if !supported() {
        return false;
    }
    let (Some(lock), Some(socket)) = (runtime_file("gemini-quick.lock"), runtime_file("gemini-quick.sock")) else {
        return false;
    };
    let Ok(lock) = File::create(lock) else {
        return false;
    };
    // 자물쇠는 이 프로그램이 끝날 때 저절로 풀린다.
    if lock.try_lock().is_err() {
        return match ask {
            Ask::Watch | Ask::Stop => true,
            Ask::Toggle => tell(&socket, TOGGLE),
            Ask::Settings => tell(&socket, SETTINGS),
        };
    }
    daemon(move || Quick::boot(ask), || String::from("gemini-quick"), Quick::update, Quick::view)
        .subscription(Quick::subscription)
        // 창 바탕은 비운다. 보이는 것은 판이 직접 그린다.
        .style(|quick: &Quick, _| iced::theme::Style {
            background_color: Color::TRANSPARENT,
            text_color: quick.palette.text_primary,
        })
        .default_font(font_regular())
        .wl_settings(ExWlSettings {
            layer_settings: LayerShellSettings { start_mode: StartMode::Background, ..Default::default() },
            ..Default::default()
        })
        .run()
        .is_ok()
}
