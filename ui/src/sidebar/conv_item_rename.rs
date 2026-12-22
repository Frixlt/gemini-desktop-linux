#![allow(unused_imports)]
use super::*;

impl App {
    pub(super) fn view_conv_item_rename(&self) -> Element<'_, Message> {
        let pal = &self.palette;
        let bg_hover = pal.bg_hover;
        let bg_active = pal.bg_active;
        let bg_composer = pal.bg_composer;
        let text_primary = pal.text_primary;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        let accent = pal.accent;
            let input = text_input(t(self.locale, "New title"), &self.rename_draft)
                .on_input(Message::RenameDraftChanged)
                .on_submit(Message::SubmitRename)
                .size(12.5)
                .padding([5, 8])
                .style(move |_, _| text_input::Style {
                    background: Background::Color(bg_composer),
                    border: Border {
                        radius: 10.0.into(),
                        width: 1.0,
                        color: accent,
                    },
                    icon: text_secondary,
                    placeholder: text_muted,
                    value: text_primary,
                    selection: bg_active,
                });

            let ok_btn = button(container(Icon::Check.view(13.0, accent)).center(Fill))
                .on_press(Message::SubmitRename)
                .padding(0)
                .width(Length::Fixed(24.0))
                .height(Length::Fixed(24.0))
                .style(move |_, status| ghost_btn_style(status, bg_hover, accent, 8.0));
            let cancel_btn = button(container(Icon::Close.view(12.0, text_secondary)).center(Fill))
                .on_press(Message::CancelRename)
                .padding(0)
                .width(Length::Fixed(24.0))
                .height(Length::Fixed(24.0))
                .style(move |_, status| ghost_btn_style(status, bg_hover, text_secondary, 8.0));

            row![input, ok_btn, cancel_btn]
                .spacing(3)
                .align_y(Alignment::Center)
                .into()
    }
}
