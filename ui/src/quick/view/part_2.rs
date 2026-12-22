#![allow(unused_imports)]
use super::*;

use iced::widget::{Space, button, column, container, mouse_area, row, scrollable, space, text, text_input, toggler};
use iced::{Alignment, Background, Border, Color, Element, Fill, Font, Length, Padding};

use super::measure::{self, LINE};
use super::{Answer, INPUT, Msg, Page, Quick, Shape, command_line};
use crate::computer_use::{Prompt, RISKS, request_text};
use crate::ghost_btn_style;
use crate::hotkey::MODIFIERS;
use crate::i18n::t;
use crate::icons::{self, Icon};
use crate::ipc::BardModeOption;
use crate::theme::{AppTheme, font_medium, font_regular, font_semibold};


impl Quick {
    pub(super) fn shortcut_page(&self) -> Vec<Line<'_>> {
        let pal = &self.palette;
        let note = |s: String, color: Color| para(s, SMALL, font_regular(), color, INNER);
        if !self.keys.settable {
            return vec![
                note(
                    self.say("The app can't set a shortcut on this desktop. Bind this command in your system's keyboard settings."),
                    pal.text_secondary,
                ),
                Line::gap(8.0),
                para(command_line(), SMALL, Font::MONOSPACE, pal.text_strong, INNER),
                Line::gap(12.0),
                Line::new(
                    30.0,
                    row![
                        space::horizontal(),
                        self.small_button(t(self.loc, "Copy"), Look::Plain, Some(Msg::CopyCommand))
                    ],
                ),
            ];
        }
        let mut chips = row![].spacing(6).align_y(Alignment::Center);
        for (bit, name) in MODIFIERS {
            let look = if self.draft.mods & bit != 0 { Look::Main } else { Look::Plain };
            chips = chips.push(self.small_button(name, look, Some(Msg::Modifier(bit))));
        }
        let (accent, soft) = (pal.accent, pal.accent_soft);
        let key = if self.draft.key == "SPACE" { "Space" } else { &self.draft.key };
        chips = chips.push(text("+").size(LABEL).color(pal.text_muted)).push(
            container(text(key).size(LABEL).font(font_semibold()).color(pal.text_strong))
                .center_y(30)
                .padding([0, 14])
                .style(move |_| container::Style {
                    background: Some(Background::Color(soft)),
                    border: Border { radius: 10.0.into(), width: 1.0, color: accent },
                    ..container::Style::default()
                }),
        );
        let same = self.keys.ours.as_ref() == Some(&self.draft);
        let told = if !self.draft.usable() {
            note(self.say("Include at least one of Super, Ctrl or Alt"), pal.warning)
        } else if let Some(other) = self.keys.taken_by(&self.draft) {
            let text = t(self.loc, "This is now used for '{name}'. Saving makes it open this box instead.");
            note(text.replace("{name}", other), pal.warning)
        } else if same {
            note(self.say("This is the current shortcut"), pal.text_muted)
        } else {
            note(self.say("Works as soon as you save"), pal.text_muted)
        };
        let save = self.new_keys().map(|_| Msg::SaveKeys);
        let mut lines = vec![
            note(self.say("Press the key you want, then pick what to hold with it."), pal.text_secondary),
            Line::gap(10.0),
            Line::new(30.0, chips),
            Line::gap(10.0),
            told,
        ];
        if let Some((stop, on)) = self.stop_key() {
            let note = match self.keys.taken_by(&stop) {
                Some(other) => t(self.loc, "{key} · Now used for '{name}'").replace("{name}", other),
                None => t(self.loc, "{key} · Stops the task and closes this box").to_string(),
            };
            lines.push(Line::gap(12.0));
            lines.push(self.switch("Shortcut to stop", note.replace("{key}", &stop.label()), on, Msg::StopKey));
        }
        lines.push(Line::gap(12.0));
        lines.push(Line::new(
            30.0,
            row![space::horizontal(), self.small_button(t(self.loc, "Save"), Look::Main, save)],
        ));
        lines
    }
    /// 앱 허락 물음.
    pub(super) fn question(&self) -> Vec<Line<'_>> {
        let pal = &self.palette;
        let Some(pending) = &self.cu().pending else {
            return Vec::new();
        };
        let ready = self.settled.as_ref() == Some(&pending.id);
        let title = t(self.loc, "Let Gemini work with {app}?").replace("{app}", &pending.app.name);
        let width = INNER - 26.0;
        let allow = |label: &'static str, look: Look, decision: &'static str| {
            self.small_button(t(self.loc, label), look, ready.then_some(Msg::Answer(decision)))
        };
        vec![
            Line::new(
                measure::height(&title, width, BODY, font_semibold()),
                row![
                    Icon::Cursor.view(16.0, pal.accent),
                    words(title, BODY, font_semibold(), pal.text_strong)
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            ),
            Line::gap(14.0),
            Line::new(
                30.0,
                row![
                    allow("Allow once", Look::Main, "once"),
                    allow("Allow for this chat", Look::Plain, "chat"),
                    allow("Always allow", Look::Plain, "always"),
                ]
                .spacing(8),
            ),
            Line::gap(8.0),
            Line::new(
                30.0,
                row![
                    self.small_button(t(self.loc, "Don’t allow"), Look::Plain, Some(Msg::Answer("deny"))),
                    space::horizontal(),
                    self.small_button(t(self.loc, "Stop task"), Look::Danger, Some(Msg::Stop)),
                ],
            ),
        ]
    }
    /// 일하는 동안의 가는 띠.
    pub(super) fn strip(&self) -> ((f32, f32), Element<'_, Msg>) {
        let pal = &self.palette;
        let cu = self.cu();
        let (tint, said, side) = match cu.control.as_str() {
            "user" if cu.active => {
                (pal.warning, "You are in control · Task paused", Some(("Hand back to Gemini", "hand_back")))
            }
            "requested" if cu.active => (pal.warning, request_text(&cu.request_kind), Some(("Take control", "take"))),
            _ if cu.active => (pal.accent, self.doing.unwrap_or("Gemini is in control"), Some(("Take control", "take"))),
            _ => (pal.accent, "Gemini is thinking…", None),
        };
        let said = t(self.loc, said);
        let mut wide = 12.0 + 14.0 + 8.0 + measure::width(said, SMALL, font_medium()) + 14.0;
        let mut line = row![
            Icon::Cursor.view(14.0, tint),
            Space::new().width(8),
            text(said).size(SMALL).font(font_medium()).color(pal.text_strong).wrapping(text::Wrapping::None),
            space::horizontal(),
        ]
        .align_y(Alignment::Center);
        let mut push = |label: &'static str, ink: Color, msg: Msg| {
            let label = t(self.loc, label);
            wide += measure::width(label, SMALL, font_medium()) + 16.0;
            let hover = pal.bg_hover;
            let face = text(label).size(SMALL).font(font_medium()).color(ink).wrapping(text::Wrapping::None);
            button(container(face).center_y(Fill))
                .on_press(msg)
                .height(20)
                .padding([0, 8])
                .style(move |_, s| ghost_btn_style(s, hover, ink, 10.0))
        };
        let side = side.map(|(label, action)| push(label, tint, Msg::Control(action)));
        let stop = push("Stop task", pal.danger, Msg::Stop);
        line = line.push(side).push(stop);
        let size = (wide + 4.0, STRIP);
        let body = container(line).height(Length::Fill).padding(Padding { top: 0.0, right: 4.0, bottom: 0.0, left: 12.0 });
        (size, self.panel(body.align_y(Alignment::Center).into(), size, STRIP / 2.0))
    }
}
pub(super) fn level_name(level: i32) -> &'static str {
    match level {
        crate::THINKING_LOW => "Low",
        crate::THINKING_HIGH => "High",
        _ => "Medium",
    }
}
