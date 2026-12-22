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
    pub(super) fn boot(ask: Ask) -> (Self, Task<Msg>) {
        let mut quick = Self {
            loc: LanguagePref::System.resolve(),
            palette: AppTheme::load_with_mode(ThemeMode::System, false),
            prefs: UIPreferences::default(),
            models: Vec::new(),
            status: RemoteStatusSnapshot::default(),
            connected: false,
            doing: None,
            surface: None,
            open: false,
            held: false,
            over: false,
            resident: false,
            quiet: 0,
            input: String::new(),
            page: None,
            confirm: None,
            settled: None,
            trouble: None,
            seq: 0,
            run: None,
            finished: None,
            answer: None,
            talk: Talk::default(),
            keys: Keys::default(),
            draft: Combo::default(),
            stop_choice: None,
            warmed: false,
        };
        let first = if ask == Ask::Watch {
            Task::batch([load_prefs(), later(LINGER, Msg::Quit(0))])
        } else {
            quick.update(Msg::Call(ask))
        };
        (quick, first)
    }
    pub(super) fn cu(&self) -> &ComputerUseState {
        &self.status.computer_use
    }
    /// 조작 중이거나 답을 기다린다.
    pub(super) fn working(&self) -> bool {
        let cu = self.cu();
        self.run.is_some()
            || cu.pending.is_some()
            || (cu.active && self.finished.as_deref() != Some(cu.session_id.as_str()))
    }
    pub(super) fn shape(&self) -> Option<Shape> {
        if self.cu().pending.is_some() {
            Some(Shape::Card)
        } else if self.working() {
            Some(Shape::Strip)
        } else {
            self.open.then_some(Shape::Bar)
        }
    }
    pub(super) fn subscription(&self) -> Subscription<Msg> {
        let input = event::listen_with(|event, status, id| match event {
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => Some(Msg::Clicked(id)),
            iced::Event::Keyboard(keyboard::Event::KeyPressed { key, physical_key, modifiers, .. }) => {
                if key == Key::Named(key::Named::Escape) {
                    Some(Msg::Escape(id))
                } else {
                    // 입력칸이 받은 글자는 여기로 오지 않는다.
                    (status == event::Status::Ignored).then_some(Msg::Key(physical_key, modifiers))
                }
            }
            _ => None,
        });
        Subscription::batch([
            input,
            ipc::stream_remote_events_subscription(ipc::active_profile()).map(Msg::Remote),
            Subscription::run(listen),
        ])
    }
    pub(super) fn view(&self, id: Id) -> Element<'_, Msg> {
        match &self.surface {
            Some(s) if s.id == id => self.draw(s.shape).1,
            _ => Space::new().into(),
        }
    }
    pub(super) fn update(&mut self, message: Msg) -> Task<Msg> {
        let task = self.react(message);
        Task::batch([task, self.sync()])
    }
    /// 보여야 할 것에 맞춰 표면을 띄우고, 거두고, 크기를 맞춘다.
    pub(super) fn sync(&mut self) -> Task<Msg> {
        let Some(shape) = self.shape() else {
            self.over = false;
            let Some(old) = self.surface.take() else {
                return Task::none();
            };
            self.quiet += 1;
            let close = Task::done(Msg::RemoveWindow(old.id));
            return if self.resident {
                close
            } else {
                Task::batch([close, later(LINGER, Msg::Quit(self.quiet))])
            };
        };
        let (wide, high) = self.draw(shape).0;
        let size = (wide.ceil() as u32, high.ceil() as u32);
        let held = shape == Shape::Bar && self.held;
        let keyboard = if held { KeyboardInteractivity::Exclusive } else { KeyboardInteractivity::None };

        if let Some(now) = self.surface.as_mut().filter(|s| s.shape == shape) {
            let mut tasks = Vec::new();
            if now.size != size {
                now.size = size;
                tasks.push(Task::done(Msg::LayoutChange {
                    id: now.id,
                    anchor: Anchor::Top,
                    size: LayerSize::px(size.0, size.1),
                }));
            }
            if now.held != held {
                now.held = held;
                tasks.push(Task::done(Msg::KeyboardInteractivityChange {
                    id: now.id,
                    keyboard_interactivity: keyboard,
                }));
                if held {
                    tasks.push(focus());
                }
            }
            return Task::batch(tasks);
        }

        let close = self.surface.take().map_or_else(Task::none, |old| Task::done(Msg::RemoveWindow(old.id)));
        self.over = false;
        let mode = ThemeMode::from_str(&self.prefs.theme_mode);
        self.palette = AppTheme::load_with_mode(mode, false);
        let (top, zone) = match shape {
            // 띠는 위쪽 막대 자리에 겹쳐, 일하는 앱의 창을 가리지 않는다.
            Shape::Strip => (1, Some(-1)),
            Shape::Bar | Shape::Card => (8, None),
        };
        let (id, show) = Msg::layershell_open(NewLayerShellSettings {
            size: LayerSize::px(size.0, size.1),
            anchor: Anchor::Top,
            layer: Layer::Overlay, // 전체 화면 앱 위에도 보여야 한다
            margin: Some(Margin { top, right: 0, bottom: 0, left: 0 }),
            exclusive_zone: zone,
            keyboard_interactivity: keyboard,
            namespace: Some(NAMESPACE.into()),
            ..Default::default()
        });
        self.surface = Some(Surface { id, shape, size, held });
        Task::batch([close, show, if held { focus() } else { Task::none() }])
    }
    pub(super) fn summon(&mut self, page: Option<Page>) -> Task<Msg> {
        self.open = true;
        self.held = true;
        let open = page.map_or_else(Task::none, |p| self.go(Some(p)));
        // 앱에서 바꾼 설정과 모델을 따라간다.
        Task::batch([open, load_prefs(), load_models(None), self.keep_warm()])
    }
    pub(super) fn dismiss(&mut self) -> Task<Msg> {
        self.open = false;
        self.held = false;
        self.page = None;
        self.confirm = None;
        self.trouble = None;
        self.answer = None;
        self.input.clear();
        self.talk = Talk::default();
        self.keep_warm()
    }
    /// 글을 치는 동안 빠른 모드 연결을 미리 열어 둔다. 보낼 때 연결 시간이 빠진다.
    /// 열어 두기만 하면 요금이 들지 않는다. 데몬은 90초 안에 안 쓰면 스스로 닫는다.
    pub(super) fn keep_warm(&mut self) -> Task<Msg> {
        let typing = self.open && self.held && self.run.is_none() && self.cu().fast_ready();
        if typing == self.warmed {
            return Task::none();
        }
        self.warmed = typing;
        // 옛 데몬은 이 말을 몰라 오류를 내지만, 미리 못 열 뿐이니 알리지 않는다.
        Task::perform(ipc::control_computer_use(if typing { "warm" } else { "cool" }), |_| Msg::Focused)
    }
    pub(super) fn go(&mut self, page: Option<Page>) -> Task<Msg> {
        self.page = page;
        self.trouble = None;
        match page {
            Some(Page::Main | Page::Shortcut) => {
                self.draft = self.keys.ours.clone().unwrap_or_default();
                self.stop_choice = None;
                Task::batch([Task::perform(hotkey::read(), Msg::Keys), focus()])
            }
            Some(Page::Model) => Task::none(),
            None => focus(),
        }
    }
    pub(super) fn patch(&self, patch: serde_json::Value) -> Task<Msg> {
        Task::perform(ipc::patch_computer_use(patch), Msg::State)
    }
    pub(super) fn fail(&mut self, reason: &str) -> Task<Msg> {
        self.answer = Some(Answer { text: reason.to_string(), failed: true, copied: false });
        self.open = true;
        Task::none()
    }
    pub(super) fn submit(&mut self) -> Task<Msg> {
        let request = self.input.trim().to_string();
        if request.is_empty() || self.working() {
            return Task::none();
        }
        self.page = None;
        if !self.connected {
            return self.fail(t(
                self.loc,
                "Can't reach the gemini-remote daemon. Run this in a terminal: systemctl --user start gemini-remote",
            ));
        }
        if !self.cu().enabled {
            self.confirm = Some(Prompt::Enable { send: true });
            return Task::none();
        }
        if self.cu().fast_ready() {
            return self.start(request);
        }
        if let Some(reason) = self.status.computer_use_blocker() {
            return self.fail(t(self.loc, reason));
        }
        if self.models.is_empty() {
            return load_models(Some(request));
        }
        self.start(request)
    }
    /// 멈추기 단축키와, 그것을 걸지. 남이 쓰는 것은 사용자가 켜야만 바꾼다.
    pub(super) fn stop_key(&self) -> Option<(Combo, bool)> {
        let combo = self.draft.stop()?;
        let free = self.keys.taken_by(&combo).is_none();
        let on = self.stop_choice.unwrap_or(free && (self.keys.stop.is_some() || self.keys.ours.is_none()));
        Some((combo, on))
    }
    /// 새로 저장할 단축키들. 바뀐 것이 없거나 쓸 수 없으면 없다.
    pub(super) fn new_keys(&self) -> Option<(Combo, Option<Combo>)> {
        let stop = self.stop_key().and_then(|(combo, on)| on.then_some(combo));
        let same = self.keys.ours.as_ref() == Some(&self.draft) && self.keys.stop == stop;
        (self.draft.usable() && !same).then(|| (self.draft.clone(), stop))
    }
    /// 보통 모드에서 쓸 모델. 따로 고르지 않았으면 앱에서 고른 것이다.
    pub(super) fn model(&self) -> Option<&BardModeOption> {
        let by_id = |id: &str| self.models.iter().find(|m| !id.is_empty() && m.id == id);
        by_id(&self.prefs.quick_model_id)
            .or_else(|| by_id(&self.prefs.selected_model_id))
            .or_else(|| self.picker().next())
    }
    pub(super) fn picker(&self) -> impl Iterator<Item = &BardModeOption> {
        let any = self.models.iter().any(|m| m.in_picker);
        self.models.iter().filter(move |m| m.in_picker || !any)
    }
    pub(super) fn level(&self) -> i32 {
        self.prefs
            .quick_thinking_level
            .or(Some(self.prefs.thinking_level))
            .filter(|l| *l > 0)
            .unwrap_or(crate::THINKING_MEDIUM)
    }
    pub(super) fn request(&self, request: &str, fast: bool) -> ChatStreamRequest {
        let model = self.model().filter(|_| !fast);
        let text = if mentions_computer_use(request) {
            request.to_string()
        } else {
            format!("@{MENTION} {request}")
        };
        ChatStreamRequest {
            text,
            quoted_text: String::new(),
            conversation_id: self.talk.conversation.clone(),
            parent_request_id: self.talk.request.clone(),
            parent_response_id: self.talk.response.clone(),
            temporary: false,
            bot_id: String::new(),
            project_id: String::new(),
            mode_category: model.map_or(0, |m| m.mode_category),
            mode_variant_id: model.map_or_else(String::new, |m| m.id.clone()),
            skip_thinking: false,
            thinking_level: if model.is_some_and(|m| m.supports_thinking) { self.level() } else { 0 },
            feature_mode: 0,
            personal_intelligence: self.prefs.personal_intelligence,
            agent_task: true,
            agent_direct_message: false,
            target_device_id: self.status.device_id.clone(),
            target_device_name: self.status.device_name.clone(),
            file_paths: Vec::new(),
            fast_computer_use: fast,
        }
    }
    pub(super) fn start(&mut self, request: String) -> Task<Msg> {
        let fast = self.cu().fast_ready();
        if fast {
            self.talk = Talk::default();
        }
        let body = self.request(&request, fast);
        self.seq += 1;
        let seq = self.seq;
        let (work, handle) = Task::run(ipc::stream_chat(body), move |ev| Msg::Stream(seq, ev)).abortable();
        self.run = Some(Run { handle, request, text: String::new(), fast });
        self.warmed = false; // 미리 연 연결은 이 부탁이 가져간다
        self.finished = None;
        self.doing = None;
        self.answer = None;
        self.confirm = None;
        self.page = None;
        self.input.clear();
        // 키보드를 놓는다. 일할 앱이 글자를 받아야 한다.
        self.open = false;
        self.held = false;
        work
    }
    pub(super) fn finish(&mut self) -> Option<Run> {
        self.finished = self.cu().active.then(|| self.cu().session_id.clone());
        self.run.take()
    }
    pub(super) fn stop(&mut self) -> Task<Msg> {
        let mut tasks = Vec::new();
        if self.cu().active || self.cu().pending.is_some() {
            tasks.push(Task::perform(ipc::control_computer_use("stop"), Msg::State));
        }
        self.status.computer_use.pending = None;
        if let Some(run) = self.finish() {
            run.handle.abort();
            self.seq += 1;
            if !run.fast && !self.talk.request.is_empty() {
                let abort = ipc::abort_generation(self.talk.conversation.clone(), self.talk.request.clone());
                tasks.push(Task::perform(abort, |_| Msg::Focused));
            }
        }
        tasks.push(self.dismiss());
        Task::batch(tasks)
    }
    pub(super) fn heard(&mut self, chunk: &ChatStreamChunk) {
        for (mine, new) in [
            (&mut self.talk.conversation, &chunk.conversation_id),
            (&mut self.talk.request, &chunk.request_id),
            (&mut self.talk.response, &chunk.response_id),
        ] {
            if !new.is_empty() {
                mine.clone_from(new);
            }
        }
        if let Some(run) = &mut self.run {
            if chunk.text.is_empty() {
                run.text.push_str(&chunk.delta);
            } else {
                run.text.clone_from(&chunk.text);
            }
        }
    }
    pub(super) fn streamed(&mut self, event: StreamEvent) -> Task<Msg> {
        match event {
            StreamEvent::Chunk(chunk) => self.heard(&chunk),
            StreamEvent::Done(chunk) => {
                self.heard(&chunk);
                let Some(run) = self.finish() else {
                    return Task::none();
                };
                let text = plain(&run.text);
                let text = if text.is_empty() { t(self.loc, "Done").to_string() } else { text };
                self.answer = Some(Answer { text, failed: false, copied: false });
                self.open = true;
            }
            StreamEvent::Error(error) => {
                let Some(run) = self.finish() else {
                    return Task::none();
                };
                self.input = run.request; // 고쳐서 다시 시킬 수 있게 돌려준다
                return self.fail(&error);
            }
        }
        Task::none()
    }
    pub(super) fn new_state(&mut self, state: Box<ComputerUseState>) -> Task<Msg> {
        self.status.computer_use = state;
        if !self.cu().active {
            self.finished = None;
        }
        let Some(pending) = &self.cu().pending else {
            self.settled = None;
            return Task::none();
        };
        if self.settled.as_ref() == Some(&pending.id) {
            return Task::none();
        }
        later(SETTLE, Msg::Settled(pending.id.clone()))
    }
}
