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
impl App {
    pub(super) fn cu(&self) -> &ComputerUseState {
        &self.remote_status.computer_use
    }
    /// 이 글을 빠른 모드로 보낼지. 키가 없으면 보통 방식으로 보낸다.
    pub(crate) fn runs_fast(&self, prompt: &str) -> bool {
        self.cu().fast_ready() && mentions_computer_use(prompt)
    }
    pub(super) fn save_key(&mut self, key: Key, value: String) -> Task<Message> {
        if self.computer_use.busy {
            return Task::none();
        }
        self.computer_use.busy = true;
        self.computer_use.key_field(key).error = None;
        Task::perform(ipc::set_computer_use_key(key.path(), value), move |r| {
            Message::ComputerUse(Msg::KeyDone(key, r))
        })
    }
    pub(super) fn patch_computer_use(&mut self, patch: serde_json::Value, then_send: bool) -> Task<Message> {
        if self.computer_use.busy {
            return Task::none();
        }
        self.computer_use.busy = true;
        Task::perform(ipc::patch_computer_use(patch), move |result| {
            Message::ComputerUse(Msg::Done { then_send, result })
        })
    }
    pub(super) fn attach_computer_use(&mut self) {
        if let Some(reason) = self.remote_status.computer_use_blocker() {
            self.computer_use.attached = false;
            let msg = t(self.locale, reason).to_string();
            self.show_toast(msg);
            return;
        }
        self.computer_use.attached = true;
        self.composer_mode = ComposerMode::Task;
        if !self.remote_status.device_id.is_empty() {
            self.selected_device_id = Some(self.remote_status.device_id.clone());
        }
    }
    /// 보내기 직전에 부른다. 컴퓨터 사용이 필요한데 준비가 안 됐으면 `None`을 돌려주고 글을 그대로 둔다.
    pub(crate) fn prepare_computer_use_prompt(&mut self, prompt: String) -> Option<String> {
        let mentioned = mentions_computer_use(&prompt);
        if !mentioned && !self.computer_use.attached {
            return Some(prompt);
        }
        if !self.cu().enabled {
            self.computer_use.prompt = Some(Prompt::Enable { send: true });
            return None;
        }
        self.attach_computer_use();
        if !self.computer_use.attached {
            return None;
        }
        self.computer_use.attached = false;
        Some(if mentioned { prompt } else { format!("@{MENTION} {prompt}") })
    }
    pub(crate) fn update_computer_use(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::Pick => {
                self.tools_menu_open = false;
                if self.cu().enabled {
                    self.attach_computer_use();
                } else {
                    self.computer_use.prompt = Some(Prompt::Enable { send: false });
                }
            }
            Msg::Detach => {
                self.tools_menu_open = false;
                self.computer_use.attached = false;
            }
            Msg::ClosePrompt => self.computer_use.prompt = None,
            Msg::ConfirmPrompt => {
                let Some(prompt) = self.computer_use.prompt.take() else {
                    return Task::none();
                };
                let then_send = matches!(prompt, Prompt::Enable { send: true });
                if matches!(prompt, Prompt::Enable { .. }) {
                    // 설정 창에서 켠 것이 아니라면 켠 뒤 바로 쓸 수 있게 붙인다.
                    self.computer_use.attached = !self.settings_modal_open;
                }
                return self.patch_computer_use(prompt.patch(), then_send);
            }
            Msg::ToggleEnabled => {
                if !self.cu().enabled {
                    self.computer_use.prompt = Some(Prompt::Enable { send: false });
                    return Task::none();
                }
                self.computer_use.attached = false;
                return self.patch_computer_use(serde_json::json!({"enabled": false}), false);
            }
            Msg::ToggleAllowAll => {
                if !self.cu().allow_all_apps {
                    self.computer_use.prompt = Some(Prompt::AllowAll);
                    return Task::none();
                }
                return self.patch_computer_use(serde_json::json!({"allow_all_apps": false}), false);
            }
            Msg::ToggleFastMode => {
                if !self.cu().fast_mode {
                    self.computer_use.prompt = Some(Prompt::FastMode);
                    return Task::none();
                }
                return self.patch_computer_use(serde_json::json!({"fast_mode": false}), false);
            }
            Msg::ToggleFastPlan => {
                if !self.cu().fast_plan {
                    self.computer_use.prompt = Some(Prompt::FastPlan);
                    return Task::none();
                }
                return self.patch_computer_use(serde_json::json!({"fast_plan": false}), false);
            }
            Msg::ToggleChrome => {
                if !self.cu().chrome {
                    self.computer_use.prompt = Some(Prompt::Chrome);
                    return Task::none();
                }
                return self.patch_computer_use(serde_json::json!({"chrome": false}), false);
            }
            Msg::KeyInput(key, value) => self.computer_use.key_field(key).input = value,
            Msg::SaveKey(key) => {
                let value = self.computer_use.key_field(key).input.0.trim().to_string();
                if value.is_empty() {
                    return Task::none();
                }
                return self.save_key(key, value);
            }
            Msg::ClearKey(key) => return self.save_key(key, String::new()),
            Msg::KeyDone(key, result) => {
                self.computer_use.busy = false;
                match result {
                    Ok(state) => {
                        self.computer_use.key_field(key).input = Secret::default();
                        self.remote_status.computer_use = state;
                    }
                    Err(e) => self.computer_use.key_field(key).error = Some(e),
                }
            }
            Msg::OpenUrl(url) => {
                crate::open_safe_external_url(url);
            }
            Msg::OpenQuick => crate::quick::open_app("--ask-settings"),
            Msg::ToggleRisks => self.computer_use.risks_open = !self.computer_use.risks_open,
            Msg::OpenPicker(list) => {
                self.computer_use.picker_query.clear();
                if self.computer_use.picker == Some(list) {
                    self.computer_use.picker = None;
                    return Task::none();
                }
                self.computer_use.picker = Some(list);
                return Task::perform(ipc::list_computer_use_apps(), |r| {
                    Message::ComputerUse(Msg::AppsLoaded(r))
                });
            }
            Msg::AppsLoaded(Ok(apps)) => self.computer_use.apps = apps,
            Msg::AppsLoaded(Err(e)) => {
                self.computer_use.picker = None;
                self.error_banner = Some(format!("{}: {e}", t(self.locale, "Couldn’t load the app list")));
            }
            Msg::PickerQuery(q) => self.computer_use.picker_query = q,
            Msg::AddApp(list, idx) => {
                self.computer_use.picker = None;
                let Some(app) = self.computer_use.apps.get(idx).cloned() else {
                    return Task::none();
                };
                let mut apps = self.app_list(list).to_vec();
                apps.push(app);
                return self.save_app_list(list, &apps);
            }
            Msg::RemoveApp(list, idx) => {
                let mut apps = self.app_list(list).to_vec();
                if idx < apps.len() {
                    apps.remove(idx);
                }
                return self.save_app_list(list, &apps);
            }
            Msg::Answer(decision) => {
                let Some(pending) = &self.cu().pending else {
                    return Task::none();
                };
                let id = pending.id.clone();
                self.computer_use.risks_open = false;
                return Task::perform(ipc::answer_computer_use(id, decision), |result| {
                    Message::ComputerUse(Msg::Done { then_send: false, result })
                });
            }
            Msg::Control(action) => {
                let send = Task::perform(ipc::control_computer_use(action), |result| {
                    Message::ComputerUse(Msg::Done { then_send: false, result })
                });
                // 멈춤은 조작뿐 아니라 이 대화의 답변 생성도 함께 멈춘다.
                let st = self.cu();
                let owner = st.pending.as_ref().map_or(&st.session_id, |p| &p.session_id);
                // 빠른 모드는 대화가 없어 데몬이 만든 "fast-" 번호를 쓴다.
                let mine = self.active_conv_id.as_ref() == Some(owner) || owner.starts_with("fast-");
                if action == "stop" && self.is_streaming && mine {
                    return Task::batch([send, self.update(Message::AbortStream)]);
                }
                return send;
            }
            Msg::Done { then_send, result } => {
                self.computer_use.busy = false;
                match result {
                    Ok(state) => {
                        self.remote_status.computer_use = state;
                        if self.computer_use.attached {
                            self.attach_computer_use();
                            if then_send && self.computer_use.attached {
                                return self.update(Message::SendPrompt);
                            }
                        }
                    }
                    Err(e) => {
                        self.computer_use.attached = false;
                        self.error_banner = Some(format!("{}: {e}", t(self.locale, "Couldn’t update computer use")));
                    }
                }
            }
        }
        Task::none()
    }
    pub(super) fn app_list(&self, list: AppList) -> &[ComputerUseApp] {
        match list {
            AppList::Allowed => &self.cu().allowed_apps,
            AppList::Blocked => &self.cu().blocked_apps,
        }
    }
    pub(super) fn save_app_list(&mut self, list: AppList, apps: &[ComputerUseApp]) -> Task<Message> {
        let key = match list {
            AppList::Allowed => "allowed_apps",
            AppList::Blocked => "blocked_apps",
        };
        self.patch_computer_use(serde_json::json!({ key: apps }), false)
    }
    /// 테두리가 있는 작은 버튼. `primary`면 강조색으로 채운다.
    pub(super) fn cu_button<'a>(&self, label: &'a str, primary: bool, msg: Option<Message>) -> Element<'a, Message> {
        let pal = &self.palette;
        let (accent, accent_fg, bg, hover, border, fg) =
            (pal.accent, pal.accent_fg, pal.bg_composer, pal.bg_hover, pal.border_subtle, pal.text_primary);
        button(text(label).size(12.5).font(font_medium()))
            .on_press_maybe(msg)
            .padding([6, 12])
            .style(move |_, status| {
                let hovered = matches!(status, button::Status::Hovered);
                button::Style {
                    background: Some(Background::Color(match (primary, hovered) {
                        (true, true) => Color { a: 0.88, ..accent },
                        (true, false) => accent,
                        (false, true) => hover,
                        (false, false) => bg,
                    })),
                    text_color: if primary { accent_fg } else { fg },
                    border: Border {
                        radius: 10.0.into(),
                        width: if primary { 0.0 } else { 1.0 },
                        color: border,
                    },
                    ..button::Style::default()
                }
            })
            .into()
    }
    pub(super) fn cu_risk_list(&self) -> Element<'_, Message> {
        let pal = &self.palette;
        let mut col = column![].spacing(5);
        for line in RISKS {
            col = col.push(
                row![
                    text("•").size(12).color(pal.text_muted),
                    text(t(self.locale, line))
                        .size(12)
                        .color(pal.text_secondary)
                        .width(Fill)
                        .wrapping(text::Wrapping::WordOrGlyph),
                ]
                .spacing(6),
            );
        }
        col.into()
    }
    /// 화면 위쪽에 붙는 컴퓨터 사용 안내. 앱 허락 > 제어 상태 > 멈춘 이유 순으로 하나만 보인다.
    pub(crate) fn view_computer_use_bar(&self) -> Option<Element<'_, Message>> {
        let st = self.cu();
        let loc = self.locale;
        let pal = &self.palette;
        let cu = |m: Msg| Some(Message::ComputerUse(m));
        let label = |s: String| {
            text(s)
                .size(13)
                .font(font_medium())
                .color(pal.text_strong)
                .width(Fill)
                .wrapping(text::Wrapping::WordOrGlyph)
        };

        let (tint, body): (Color, Element<'_, Message>) = if let Some(p) = &st.pending {
            let question = t(loc, "Let Gemini work with {app}?").replace("{app}", &p.app.name);
            let hover = pal.bg_hover;
            let link = |label: &'static str, msg: Msg, color: Color| {
                button(text(t(loc, label)).size(12).color(color))
                    .on_press(Message::ComputerUse(msg))
                    .padding([4, 8])
                    .style(move |_, s| ghost_btn_style(s, hover, color, 8.0))
            };
            let mut col = column![
                row![Icon::Cursor.view(16.0, pal.accent), label(question)]
                    .spacing(8)
                    .align_y(Alignment::Center),
                row![
                    self.cu_button(t(loc, "Allow once"), true, cu(Msg::Answer("once"))),
                    self.cu_button(t(loc, "Allow for this chat"), false, cu(Msg::Answer("chat"))),
                    self.cu_button(t(loc, "Always allow"), false, cu(Msg::Answer("always"))),
                    self.cu_button(t(loc, "Don’t allow"), false, cu(Msg::Answer("deny"))),
                ]
                .spacing(8)
                .wrap(),
                row![
                    link("Review risks", Msg::ToggleRisks, pal.text_secondary),
                    link("Allow all apps without asking…", Msg::ToggleAllowAll, pal.accent),
                    space::horizontal(),
                    link("Stop task", Msg::Control("stop"), pal.danger),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            ]
            .spacing(9);
            if self.computer_use.risks_open {
                col = col.push(self.cu_risk_list());
            }
            (pal.accent, col.into())
        } else if st.active {
            let stop = self.cu_button(t(loc, "Stop task"), false, cu(Msg::Control("stop")));
            let (title, main) = match st.control.as_str() {
                "user" => (
                    t(loc, "You are in control · Task paused").to_string(),
                    self.cu_button(t(loc, "Hand back to Gemini"), true, cu(Msg::Control("hand_back"))),
                ),
                "requested" => (
                    t(loc, request_text(&st.request_kind)).to_string(),
                    self.cu_button(t(loc, "Take control"), true, cu(Msg::Control("take"))),
                ),
                _ => (
                    match action_label(&self.remote_status.current_tool) {
                        Some(now) => format!("{} · {}", t(loc, "Gemini is in control"), t(loc, now)),
                        None => t(loc, "Gemini is in control").to_string(),
                    },
                    self.cu_button(t(loc, "Take control"), true, cu(Msg::Control("take"))),
                ),
            };
            let tint = if st.control == "gemini" { pal.accent } else { pal.warning };
            let content = row![Icon::Cursor.view(16.0, tint), label(title), main, stop]
                .spacing(8)
                .align_y(Alignment::Center);
            (tint, content.into())
        } else {
            let reason = match st.stopped_reason.as_str() {
                "locked" => "Computer use was stopped because the screen was locked. Unlock it and try again.",
                "no_display" => "Computer use was stopped because no display is on. Turn on a display and try again.",
                _ => return None,
            };
            let content = row![
                Icon::Cursor.view(16.0, pal.warning),
                label(t(loc, reason).to_string()),
                self.cu_button(t(loc, "Close"), false, cu(Msg::Control("dismiss"))),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            (pal.warning, content.into())
        };
        Some(
            container(body)
                .padding([10, 18])
                .width(Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(Color { a: 0.10, ..tint })),
                    ..container::Style::default()
                })
                .into(),
        )
    }
}
