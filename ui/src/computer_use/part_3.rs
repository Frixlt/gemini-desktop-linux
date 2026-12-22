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
    /// 켜기·모두 허용 확인 창.
    pub(crate) fn view_computer_use_prompt(&self, prompt: Prompt) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let (bg, border) = (pal.bg_popover, pal.border_subtle);
        let [title, body, yes, no] = prompt.texts();
        let mut col = column![
            row![
                Icon::Cursor.view(20.0, pal.accent),
                text(t(loc, title)).size(17).font(font_semibold()).color(pal.text_strong),
            ]
            .spacing(9)
            .align_y(Alignment::Center),
            text(t(loc, body))
                .size(13)
                .color(pal.text_primary)
                .wrapping(text::Wrapping::WordOrGlyph),
            self.cu_risk_list(),
        ]
        .spacing(13);
        if matches!(prompt, Prompt::Enable { .. })
            && let Some(reason) = self.remote_status.computer_use_blocker()
        {
            col = col.push(
                text(t(loc, reason))
                    .size(12.5)
                    .font(font_medium())
                    .color(pal.warning)
                    .wrapping(text::Wrapping::WordOrGlyph),
            );
        }
        col = col.push(
            row![
                space::horizontal(),
                self.cu_button(t(loc, no), false, Some(Message::ComputerUse(Msg::ClosePrompt))),
                self.cu_button(t(loc, yes), true, Some(Message::ComputerUse(Msg::ConfirmPrompt))),
            ]
            .spacing(8),
        );
        let backdrop = mouse_area(container(space::horizontal()).width(Fill).height(Fill).style(|_| {
            container::Style {
                background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.28))),
                ..container::Style::default()
            }
        }))
        .on_press(Message::ComputerUse(Msg::ClosePrompt));
        let card = container(col).width(Length::Fixed(460.0)).padding(20).style(move |_| container::Style {
            background: Some(Background::Color(bg)),
            border: Border { radius: 20.0.into(), width: 1.0, color: border },
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.24),
                offset: Vector::new(0.0, 12.0),
                blur_radius: 36.0,
            },
            ..container::Style::default()
        });
        // 카드 안을 눌렀을 때 뒤 배경이 눌려 닫히지 않게 한다.
        stack![backdrop, container(iced::widget::opaque(card)).center(Fill)]
            .width(Fill)
            .height(Fill)
            .into()
    }
    /// 설정 창의 "컴퓨터 사용" 카드.
    pub(crate) fn view_computer_use_settings(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let st = self.cu();
        let bg_chip = pal.bg_chip;
        let idle = !self.computer_use.busy;
        let switch_row = |title: &'static str, desc: &'static str, on: bool, msg: Msg| {
            row![
                column![
                    text(t(loc, title)).size(12.5).font(font_medium()).color(pal.text_primary),
                    text(t(loc, desc))
                        .size(11.5)
                        .color(pal.text_muted)
                        .wrapping(text::Wrapping::WordOrGlyph),
                ]
                .spacing(3)
                .width(Fill),
                self.cu_button(
                    t(loc, if on { "On" } else { "Off" }),
                    on,
                    idle.then_some(Message::ComputerUse(msg)),
                ),
            ]
            .spacing(12)
            .align_y(Alignment::Center)
        };
        let mut col = column![
            row![
                Icon::Cursor.view(16.0, pal.text_strong),
                text(t(loc, "Computer use")).size(14.5).font(font_semibold()).color(pal.text_strong),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            switch_row(
                "Let Gemini use applications on this computer",
                "It sees the screen and works with the mouse and keyboard",
                st.enabled,
                Msg::ToggleEnabled,
            ),
        ]
        .spacing(12);
        if let Some(reason) = self.cu().closed_reason() {
            col = col.push(
                text(t(loc, reason))
                    .size(12)
                    .color(pal.warning)
                    .wrapping(text::Wrapping::WordOrGlyph),
            );
        }
        if st.enabled {
            col = col.push(switch_row(
                "Allow all apps",
                "Uses apps right away without asking for each one",
                st.allow_all_apps,
                Msg::ToggleAllowAll,
            ));
            if !st.allow_all_apps {
                col = col.push(self.view_cu_app_list(AppList::Allowed, "Allowed apps", "Gemini can use these apps without asking"));
            }
            col = col.push(self.view_cu_app_list(AppList::Blocked, "Blocked apps", "Gemini is never allowed to use these apps"));
            col = col.push(switch_row(
                "Fast mode (experimental)",
                "Works faster with the real-time API. Needs an API key",
                st.fast_mode,
                Msg::ToggleFastMode,
            ));
            if st.fast_mode {
                col = col.push(switch_row(
                    "Plan mode (experimental)",
                    st.plan_note(),
                    st.fast_plan,
                    Msg::ToggleFastPlan,
                ));
            }
            if st.fast_mode || st.live.has_key {
                col = col.push(self.view_live_key());
            }
            col = col.push(switch_row(
                "Chrome control (experimental)",
                "Works on web pages in a new Chrome tab. It does not touch the tabs you are using",
                st.chrome,
                Msg::ToggleChrome,
            ));
            if st.chrome || st.chrome_has_key {
                col = col.push(self.view_chrome_key());
            }
            if let Some(warning) = st.slow_pc_warning() {
                col = col.push(
                    text(t(loc, warning))
                        .size(12)
                        .color(pal.warning)
                        .wrapping(text::Wrapping::WordOrGlyph),
                );
            }
            col = col.push(
                row![
                    column![
                        text(t(loc, "Open from anywhere")).size(12.5).font(font_medium()).color(pal.text_primary),
                        text(t(loc, "Press a shortcut to get a small box and ask right away"))
                            .size(11.5)
                            .color(pal.text_muted)
                            .wrapping(text::Wrapping::WordOrGlyph),
                    ]
                    .spacing(3)
                    .width(Fill),
                    self.cu_button(t(loc, "Set up"), false, Some(Message::ComputerUse(Msg::OpenQuick))),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            );
        }
        container(col)
            .padding(14)
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_chip)),
                border: Border { radius: 14.0.into(), ..Border::default() },
                ..container::Style::default()
            })
            .into()
    }
    /// 빠른 모드의 API 키와 이번 달 사용량.
    pub(super) fn view_live_key(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let idle = !self.computer_use.busy;
        let live = &self.cu().live;
        let note = |s: String, color: Color| {
            text(s).size(11.5).color(color).wrapping(text::Wrapping::WordOrGlyph).width(Fill)
        };
        let mut col = column![].spacing(8);
        if live.has_key {
            col = col
                .push(
                    row![
                        note(t(loc, "API key saved").to_string(), pal.text_primary),
                        self.cu_button(t(loc, "Remove key"), false, idle.then_some(Message::ComputerUse(Msg::ClearKey(Key::Live)))),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .push(
                    row![
                        note(self.cu().live_usage(loc), pal.text_primary),
                        self.cu_button(
                            t(loc, "View remaining credits"),
                            false,
                            Some(Message::ComputerUse(Msg::OpenUrl(CREDIT_URL))),
                        ),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .push(note(
                    t(loc, "An estimate of what this app used. Only Google’s billing page shows your remaining credits.").to_string(),
                    pal.text_muted,
                ));
        } else {
            col = col
                .push(self.key_input_row(Key::Live, "Gemini API key", Some(("Create a key", KEY_URL))))
                .push(note(
                    t(loc, "Until you add a key, tasks run the normal way. The key is stored only on this computer.").to_string(),
                    pal.text_muted,
                ));
        }
        if let Some(e) = &self.computer_use.live_key.error {
            col = col.push(note(e.clone(), pal.warning));
        }
        col.into()
    }
    /// 키를 넣는 칸과 저장 단추. `get`은 키를 얻는 곳을 여는 단추다.
    pub(super) fn key_input_row(&self, key: Key, hint: &'static str, get: Option<(&'static str, &'static str)>) -> Element<'_, Message> {
        let loc = self.locale;
        let idle = !self.computer_use.busy;
        let value = match key {
            Key::Live => &self.computer_use.live_key.input.0,
            Key::Chrome => &self.computer_use.chrome_key.input.0,
        };
        let save = (idle && !value.trim().is_empty()).then_some(Message::ComputerUse(Msg::SaveKey(key)));
        let mut line = row![
            text_input(t(loc, hint), value)
                .secure(true)
                .on_input(move |k| Message::ComputerUse(Msg::KeyInput(key, Secret(k))))
                .on_submit_maybe(save.clone())
                .size(12.5)
                .padding(8),
            self.cu_button(t(loc, if idle { "Save" } else { "Checking…" }), true, save),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if let Some((label, url)) = get {
            line = line.push(self.cu_button(t(loc, label), false, Some(Message::ComputerUse(Msg::OpenUrl(url)))));
        }
        line.into()
    }
    /// 크롬 조종의 열쇠와 준비물.
    pub(super) fn view_chrome_key(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let st = self.cu();
        let idle = !self.computer_use.busy;
        let note = |s: &'static str, color: Color| {
            text(t(loc, s)).size(11.5).color(color).wrapping(text::Wrapping::WordOrGlyph).width(Fill)
        };
        let mut col = column![].spacing(8);
        let missing = match st.chrome_need.as_str() {
            "extension" => Some(("Chrome does not have the Playwright Extension. Install it first", "Get the extension", EXTENSION_URL)),
            "node" => Some(("Node.js is missing. Install it, then restart the daemon", "Open Node.js site", NODE_URL)),
            _ => None,
        };
        if let Some((what, label, url)) = missing {
            col = col.push(
                row![
                    note(what, pal.warning),
                    self.cu_button(t(loc, label), false, Some(Message::ComputerUse(Msg::OpenUrl(url)))),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        if st.chrome_has_key {
            col = col.push(
                row![
                    note("Chrome key saved", pal.text_primary),
                    self.cu_button(
                        t(loc, "Remove Chrome key"),
                        false,
                        idle.then_some(Message::ComputerUse(Msg::ClearKey(Key::Chrome))),
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        } else if missing.is_none() {
            col = col
                .push(self.key_input_row(Key::Chrome, "Chrome key", None))
                .push(note(
                    "Click Playwright Extension in the Chrome toolbar to see the key, then copy it here as is. The key is stored only on this computer.",
                    pal.text_muted,
                ));
        }
        if let Some(e) = &self.computer_use.chrome_key.error {
            col = col.push(text(e).size(11.5).color(pal.warning).wrapping(text::Wrapping::WordOrGlyph));
        }
        col.into()
    }
    pub(super) fn view_cu_app_list(&self, list: AppList, title: &'static str, desc: &'static str) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let (hover, fg) = (pal.bg_hover, pal.text_primary);
        let idle = !self.computer_use.busy;
        let open = self.computer_use.picker == Some(list);
        let mut col = column![
            row![
                column![
                    text(t(loc, title)).size(12.5).font(font_medium()).color(pal.text_primary),
                    text(t(loc, desc)).size(11.5).color(pal.text_muted),
                ]
                .spacing(3)
                .width(Fill),
                self.cu_button(
                    t(loc, if open { "Close" } else { "Add app" }),
                    false,
                    idle.then_some(Message::ComputerUse(Msg::OpenPicker(list))),
                ),
            ]
            .align_y(Alignment::Center),
        ]
        .spacing(6);
        for (idx, app) in self.app_list(list).iter().enumerate() {
            col = col.push(
                row![
                    text(&app.name).size(12.5).color(pal.text_secondary).width(Fill),
                    button(Icon::Close.view(12.0, pal.text_secondary))
                        .on_press_maybe(
                            idle.then_some(Message::ComputerUse(Msg::RemoveApp(list, idx))),
                        )
                        .padding(6)
                        .style(move |_, s| ghost_btn_style(s, hover, fg, 12.0)),
                ]
                .align_y(Alignment::Center),
            );
        }
        if open {
            let q = self.computer_use.picker_query.to_lowercase();
            let mut found = column![].spacing(2);
            let taken = self.app_list(list);
            for (idx, app) in self
                .computer_use
                .apps
                .iter()
                .enumerate()
                .filter(|(_, a)| a.name.to_lowercase().contains(&q) && !taken.iter().any(|x| x.id == a.id))
            {
                found = found.push(
                    button(text(&app.name).size(12.5).color(pal.text_primary))
                        .on_press_maybe(idle.then_some(Message::ComputerUse(Msg::AddApp(list, idx))))
                        .width(Fill)
                        .padding([5, 8])
                        .style(move |_, s| ghost_btn_style(s, hover, fg, 8.0)),
                );
            }
            col = col
                .push(
                    text_input(t(loc, "Search apps"), &self.computer_use.picker_query)
                        .on_input(|q| Message::ComputerUse(Msg::PickerQuery(q)))
                        .size(12.5)
                        .padding(8),
                )
                .push(scrollable(found).height(Length::Fixed(180.0)).width(Fill));
        }
        col.into()
    }
    /// 입력창에 붙는 "컴퓨터 사용" 칩.
    pub(crate) fn view_computer_use_chip(&self) -> Element<'_, Message> {
        let pal = &self.palette;
        let (accent, soft, hover) = (pal.accent, pal.accent_soft, pal.bg_hover);
        container(
            row![
                Icon::Cursor.view(14.0, accent),
                text(t(self.locale, "Computer use")).size(12.5).font(font_medium()).color(accent),
                button(container(Icon::Close.view(12.0, accent)).center(Fill))
                    .on_press(Message::ComputerUse(Msg::Detach))
                    .padding(0)
                    .width(Length::Fixed(18.0))
                    .height(Length::Fixed(18.0))
                    .style(move |_, s| ghost_btn_style(s, hover, accent, 9.0)),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        )
        .padding([4, 9])
        .style(move |_| container::Style {
            background: Some(Background::Color(soft)),
            border: Border { radius: 14.0.into(), width: 1.0, color: accent },
            ..container::Style::default()
        })
        .into()
    }
}
/// @ 목록에 보일 이름과 설명.
pub(crate) fn mention_entry(loc: Locale) -> (String, String, String) {
    (
        MENTION.into(),
        t(loc, "Let Gemini work with your computer to complete tasks").into(),
        t(loc, "Tool").into(),
    )
}
