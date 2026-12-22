#![allow(unused_imports)]
//! 작은 창의 그림. "지금 이 상태면 무엇을 그리나"만 안다.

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


mod part_2;
#[allow(unused_imports)]
pub use part_2::*;

pub(super) const WIDTH: f32 = 440.0;
pub(super) const PAD: f32 = 16.0;
pub(super) const INNER: f32 = WIDTH - 2.0 * PAD;
pub(super) const EDGE: f32 = 10.0;
pub(super) const BAR: f32 = 52.0;
/// 화면 위쪽 막대(Omarchy는 26)를 넘지 않게 한다.
pub(super) const STRIP: f32 = 26.0;
/// 답이 이보다 길면 안에서 굴린다.
pub(super) const ANSWER_MAX: f32 = 300.0;
pub(super) const BODY: f32 = 13.5;
pub(super) const LABEL: f32 = 13.0;
pub(super) const SMALL: f32 = 12.0;
/// 판의 한 줄. 높이를 먼저 재고 그 높이대로 그린다.
pub(super) struct Line<'a> {
    pub(super) high: f32,
    pub(super) body: Element<'a, Msg>,
    /// 글 양옆으로 더 나오는 폭. 누르는 줄은 밝아지는 자리만 넓고 글은 다른 줄과 맞는다.
    pub(super) edge: f32,
}
impl<'a> Line<'a> {
    pub(super) fn new(high: f32, body: impl Into<Element<'a, Msg>>) -> Self {
        Self { high, body: body.into(), edge: 0.0 }
    }

    pub(super) fn gap(high: f32) -> Self {
        Self::new(high, Space::new())
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    Main,
    Plain,
    Danger,
}
pub(super) fn words<'a>(content: String, size: f32, font: Font, color: Color) -> text::Text<'a> {
    text(content)
        .size(size)
        .font(font)
        .line_height(LINE)
        .color(color)
        .wrapping(text::Wrapping::WordOrGlyph)
        .width(Fill)
}
/// 여러 줄이 될 수 있는 글 한 덩이.
pub(super) fn para<'a>(content: String, size: f32, font: Font, color: Color, width: f32) -> Line<'a> {
    Line::new(measure::height(&content, width, size, font), words(content, size, font, color))
}
/// 고르는 줄(모델 목록, 다른 쪽으로 가는 줄)의 모양.
pub(super) fn pressable<'a>(pal: &AppTheme, body: Element<'a, Msg>, high: f32, msg: Option<Msg>) -> Line<'a> {
    let (hover, fg) = (pal.bg_hover, pal.text_primary);
    let line = Line::new(
        high,
        button(container(body).center_y(Fill))
            .on_press_maybe(msg)
            .width(Fill)
            .height(Fill)
            .padding(Padding::from([0.0, EDGE]))
            .style(move |_, s| ghost_btn_style(s, hover, fg, 10.0)),
    );
    Line { edge: EDGE, ..line }
}
impl Quick {
    pub(super) fn say(&self, key: &'static str) -> String {
        t(self.loc, key).to_string()
    }
    pub(super) fn small_button<'a>(&self, label: &'a str, look: Look, msg: Option<Msg>) -> Element<'a, Msg> {
        let pal = &self.palette;
        let off = msg.is_none();
        let (accent, accent_fg, hover, border) = (pal.accent, pal.accent_fg, pal.bg_hover, pal.border);
        let ink = match look {
            Look::Main => accent_fg,
            Look::Plain => pal.text_primary,
            Look::Danger => pal.danger,
        };
        button(container(text(label).size(12.5).font(font_medium()).wrapping(text::Wrapping::None)).center_y(Fill))
            .on_press_maybe(msg)
            .height(30)
            .padding([0, 12])
            .style(move |_, status| {
                let over = matches!(status, button::Status::Hovered | button::Status::Pressed);
                let fade = if off { 0.5 } else { 1.0 };
                let background = match (look, over) {
                    (Look::Main, true) => Some(Color { a: 0.88, ..accent }),
                    (Look::Main, false) => Some(Color { a: fade, ..accent }),
                    (_, true) => Some(hover),
                    (_, false) => None,
                };
                button::Style {
                    background: background.map(Background::Color),
                    text_color: Color { a: fade, ..ink },
                    border: Border {
                        radius: 10.0.into(),
                        width: if look == Look::Plain { 1.0 } else { 0.0 },
                        color: border,
                    },
                    ..button::Style::default()
                }
            })
            .into()
    }
    pub(super) fn icon_button<'a>(&self, icon: Icon, msg: Msg) -> Element<'a, Msg> {
        let (hover, fg) = (self.palette.bg_hover, self.palette.text_secondary);
        button(container(icon.view(18.0, fg)).center(Fill))
            .on_press(msg)
            .padding(0)
            .width(32)
            .height(32)
            .style(move |_, s| ghost_btn_style(s, hover, fg, 16.0))
            .into()
    }
    /// 창 하나의 바탕.
    pub(super) fn panel<'a>(&self, body: Element<'a, Msg>, size: (f32, f32), radius: f32) -> Element<'a, Msg> {
        let (bg, border) = (self.palette.bg_popover, self.palette.border);
        container(body)
            .width(size.0)
            .height(size.1)
            .clip(true)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg)),
                border: Border { radius: radius.into(), width: 1.0, color: border },
                ..container::Style::default()
            })
            .into()
    }
    /// 그릴 크기와 그림.
    pub(super) fn draw(&self, shape: Shape) -> ((f32, f32), Element<'_, Msg>) {
        if shape == Shape::Strip {
            return self.strip();
        }
        let (top, lines) = match shape {
            Shape::Bar => (Some(self.top()), self.sheet()),
            _ => (None, self.question()),
        };
        let mut high = if top.is_some() { BAR } else { PAD };
        let mut inside = column![];
        for line in lines {
            high += line.high;
            let side = Padding::from([0.0, PAD - line.edge]);
            inside = inside.push(container(line.body).width(Fill).height(line.high).padding(side));
        }
        let open = high > BAR || top.is_none();
        if open {
            high += PAD;
        }
        let mut all = column![];
        let pad_top = if top.is_none() { PAD } else { 0.0 };
        if let Some(top) = top {
            all = all.push(top);
        }
        all = all.push(container(inside).padding(Padding { top: pad_top, ..Padding::ZERO }));
        let size = (WIDTH, high);
        let panel = mouse_area(self.panel(all.into(), size, if open { 18.0 } else { BAR / 2.0 }))
            .on_enter(Msg::Over(true))
            .on_exit(Msg::Over(false));
        (size, panel.into())
    }
    /// 맨 윗줄: 입력칸, 또는 안쪽 설정의 제목.
    pub(super) fn top(&self) -> Element<'_, Msg> {
        let pal = &self.palette;
        let line = match self.page {
            Some(page @ (Page::Model | Page::Shortcut)) if self.confirm.is_none() => row![
                self.icon_button(Icon::ChevronLeft, Msg::Back),
                text(t(self.loc, if page == Page::Model { "Model and thinking level" } else { "Shortcut to open this" }))
                    .size(14)
                    .font(font_semibold())
                    .color(pal.text_strong),
            ],
            _ => {
                let more = self.answer.as_ref().is_some_and(|a| !a.failed) && !self.talk.conversation.is_empty();
                let hint = if more { "What next?" } else { "What should Gemini do on this computer?" };
                let (fg, hint_fg, select) = (pal.text_strong, pal.text_muted, pal.accent_soft);
                let input = text_input(t(self.loc, hint), &self.input)
                    .id(INPUT)
                    .on_input(Msg::Typed)
                    .on_submit(Msg::Submit)
                    .size(14.5)
                    .padding(0)
                    .style(move |_, _| text_input::Style {
                        background: Color::TRANSPARENT.into(),
                        border: Border::default(),
                        icon: hint_fg,
                        placeholder: hint_fg,
                        value: fg,
                        selection: select,
                    });
                // 단추 자리는 늘 비워 둔다. 나타날 때 글이 밀리지 않는다.
                let gear: Element<'_, Msg> = if self.over || self.page.is_some() {
                    let to = if self.page.is_some() { None } else { Some(Page::Main) };
                    self.icon_button(Icon::Tune, Msg::Open(to))
                } else {
                    Space::new().width(32).height(32).into()
                };
                row![icons::sparkle_color(22.0), input, gear]
            }
        };
        container(line.spacing(10).align_y(Alignment::Center))
            .height(BAR)
            .width(Fill)
            .padding(Padding { top: 0.0, right: 10.0, bottom: 0.0, left: 14.0 })
            .align_y(Alignment::Center)
            .into()
    }
    /// 입력칸 아래로 열리는 것.
    pub(super) fn sheet(&self) -> Vec<Line<'_>> {
        if let Some(prompt) = self.confirm {
            return self.confirm_page(prompt);
        }
        let mut lines = match (self.page, &self.answer) {
            (Some(Page::Main), _) => self.main_page(),
            (Some(Page::Model), _) => self.model_page(),
            (Some(Page::Shortcut), _) => self.shortcut_page(),
            (None, Some(answer)) => return self.answer_sheet(answer),
            (None, None) => return Vec::new(),
        };
        if let Some(trouble) = &self.trouble {
            lines.push(Line::gap(10.0));
            lines.push(para(trouble.clone(), SMALL, font_regular(), self.palette.warning, INNER));
        }
        lines
    }
    pub(super) fn answer_sheet<'a>(&'a self, answer: &'a Answer) -> Vec<Line<'a>> {
        let pal = &self.palette;
        let color = if answer.failed { pal.warning } else { pal.text_primary };
        let full = measure::height(&answer.text, INNER - 8.0, BODY, font_regular());
        let (fg, high) = (pal.text_muted, full.min(ANSWER_MAX));
        let body = scrollable(
            container(
                text(&answer.text)
                    .size(BODY)
                    .line_height(LINE)
                    .color(color)
                    .wrapping(text::Wrapping::WordOrGlyph)
                    .width(Fill),
            )
            .padding(Padding { right: 8.0, ..Padding::ZERO }),
        )
        .width(Fill)
        .height(Fill)
        .direction(scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(4).scroller_width(4)))
        .style(move |_, status| AppTheme::subtle_scrollable_style_with_fg(fg, status));
        let copy = t(self.loc, if answer.copied { "Copied" } else { "Copy" });
        vec![
            Line::new(high, body),
            Line::gap(12.0),
            Line::new(
                30.0,
                row![
                    space::horizontal(),
                    self.small_button(copy, Look::Plain, Some(Msg::Copy)),
                    self.small_button(t(self.loc, "Close"), Look::Plain, Some(Msg::Dismiss)),
                ]
                .spacing(8),
            ),
        ]
    }
    pub(super) fn confirm_page(&self, prompt: Prompt) -> Vec<Line<'_>> {
        let pal = &self.palette;
        let [title, body, yes, no] = prompt.texts();
        let mut lines = vec![
            para(self.say(title), 14.5, font_semibold(), pal.text_strong, INNER),
            Line::gap(6.0),
            para(self.say(body), LABEL, font_regular(), pal.text_primary, INNER),
            Line::gap(10.0),
        ];
        for risk in RISKS {
            lines.push(para(format!("• {}", t(self.loc, risk)), SMALL, font_regular(), pal.text_secondary, INNER));
            lines.push(Line::gap(3.0));
        }
        lines.push(Line::gap(9.0));
        lines.push(Line::new(
            30.0,
            row![
                space::horizontal(),
                self.small_button(t(self.loc, no), Look::Plain, Some(Msg::Confirm(false))),
                self.small_button(t(self.loc, yes), Look::Main, Some(Msg::Confirm(true))),
            ]
            .spacing(8),
        ));
        lines
    }
    pub(super) fn switch(&self, title: &'static str, note: String, on: bool, flip: fn(bool) -> Msg) -> Line<'_> {
        let pal = &self.palette;
        let width = INNER - 56.0;
        let high = measure::height(t(self.loc, title), width, LABEL, font_medium())
            + 2.0
            + measure::height(&note, width, SMALL, font_regular());
        let (track, knob, off) = (pal.accent, pal.accent_fg, pal.border);
        Line::new(
            high,
            row![
                column![
                    words(self.say(title), LABEL, font_medium(), pal.text_strong),
                    Space::new().height(2),
                    words(note, SMALL, font_regular(), pal.text_muted),
                ]
                .width(width),
                space::horizontal(),
                toggler(on).on_toggle(flip).size(22).style(move |_, _| toggler::Style {
                    background: Background::Color(if on { track } else { off }),
                    background_border_width: 0.0,
                    background_border_color: Color::TRANSPARENT,
                    foreground: Background::Color(if on { knob } else { Color::WHITE }),
                    foreground_border_width: 0.0,
                    foreground_border_color: Color::TRANSPARENT,
                    text_color: None,
                    border_radius: None,
                    padding_ratio: 0.14,
                }),
            ]
            .align_y(Alignment::Center),
        )
    }
    /// 다른 쪽으로 가는 줄. `msg`가 없으면 지금은 쓰이지 않는 설정이다.
    pub(super) fn nav(&self, title: &'static str, value: String, msg: Option<Msg>) -> Line<'_> {
        let pal = &self.palette;
        let ink = if msg.is_some() { pal.text_strong } else { pal.text_muted };
        let mut line = row![
            text(t(self.loc, title)).size(LABEL).font(font_medium()).color(ink),
            space::horizontal(),
            text(value).size(LABEL).color(pal.text_secondary).wrapping(text::Wrapping::None),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        if msg.is_some() {
            line = line.push(Icon::ChevronRight.view(14.0, pal.text_muted));
        }
        pressable(pal, line.into(), 38.0, msg)
    }
    pub(super) fn model_name(&self, model: &BardModeOption) -> String {
        let name = model.pill_label();
        if model.supports_thinking {
            format!("{name} · {}", t(self.loc, level_name(self.level())))
        } else {
            name.to_string()
        }
    }
    pub(super) fn main_page(&self) -> Vec<Line<'_>> {
        let cu = self.cu();
        let live = &cu.live;
        let usage = if live.has_key {
            cu.live_usage(self.loc)
        } else {
            self.say("Works faster with the real-time API. Needs an API key")
        };
        let mut lines = vec![Line::gap(4.0), self.switch("Fast mode (experimental)", usage, cu.fast_mode, Msg::Fast)];
        if cu.fast_mode {
            let note = self.say(cu.plan_note());
            lines.push(Line::gap(8.0));
            lines.push(self.switch("Plan mode (experimental)", note, cu.fast_plan, Msg::Plan));
        }
        if !live.has_key {
            lines.push(Line::gap(8.0));
            let label = t(self.loc, "Add an API key in the app");
            lines.push(Line::new(30.0, self.small_button(label, Look::Plain, Some(Msg::OpenApp))));
        }
        lines.push(Line::gap(12.0));
        lines.push(self.switch(
            "Allow all apps",
            self.say("Uses apps right away without asking for each one"),
            cu.allow_all_apps,
            Msg::AllowAll,
        ));
        lines.push(Line::gap(8.0));
        lines.push(if cu.fast_ready() {
            self.nav("Model and thinking level", self.say("Not used in fast mode"), None)
        } else {
            let name = self.model().map(|m| self.model_name(m)).unwrap_or_default();
            self.nav("Model and thinking level", name, Some(Msg::Open(Some(Page::Model))))
        });
        let shortcut = match &self.keys.ours {
            Some(combo) => combo.label(),
            None => self.say("None yet"),
        };
        lines.push(self.nav("Shortcut to open this", shortcut, Some(Msg::Open(Some(Page::Shortcut)))));
        lines.push(self.nav("All settings in the app", String::new(), Some(Msg::OpenApp)));
        lines
    }
    pub(super) fn model_page(&self) -> Vec<Line<'_>> {
        let pal = &self.palette;
        if self.models.is_empty() {
            return vec![para(
                self.say("Couldn't load the models. The default model will be used."),
                LABEL,
                font_regular(),
                pal.text_secondary,
                INNER,
            )];
        }
        let now = self.model();
        let mut lines = Vec::new();
        for model in self.picker() {
            let chosen = now.is_some_and(|m| m.id == model.id);
            let mut line = row![
                text(model.picker_heading()).size(LABEL).font(font_medium()).color(pal.text_strong),
                text(model.picker_subtitle()).size(SMALL).color(pal.text_muted).wrapping(text::Wrapping::None),
                space::horizontal(),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            if chosen {
                line = line.push(Icon::Check.view(16.0, pal.accent));
            }
            lines.push(pressable(pal, line.into(), 36.0, Some(Msg::Model(model.id.clone()))));
        }
        if now.is_some_and(|m| m.supports_thinking) {
            lines.push(Line::gap(10.0));
            let mut chips = row![
                text(t(self.loc, "Thinking level")).size(LABEL).font(font_medium()).color(pal.text_strong),
                space::horizontal(),
            ]
            .spacing(6)
            .align_y(Alignment::Center);
            for level in [crate::THINKING_LOW, crate::THINKING_MEDIUM, crate::THINKING_HIGH] {
                let look = if self.level() == level { Look::Main } else { Look::Plain };
                chips = chips.push(self.small_button(t(self.loc, level_name(level)), look, Some(Msg::Level(level))));
            }
            lines.push(Line::new(30.0, chips));
        }
        lines
    }
}
