#![allow(unused_imports)]
use super::*;
use std::collections::{HashMap, HashSet};

use crate::Message;
use crate::i18n::{Locale, t};
use crate::icons::Icon;
use crate::ipc::{GeneratedImage, TurnArtifact};
use crate::theme::{AppTheme, font_bold, font_medium, font_semibold};
use iced::alignment;
use iced::font::Weight;
use iced::widget::{
    button, checkbox, column, container, image, markdown, row, scrollable, space, text,
};
use iced::{Alignment, Background, Border, Color, Element, Fill, Length, Padding, Pixels};


impl<'p> GeminiMarkdownViewer<'p> {

/// Custom GFM table renderer with shaded header, row dividers, `<br>` cell breaks, balanced widths, horizontal scroll, and copy button.
    pub(super) fn render_custom_table<'a>(
        &self,
        settings: markdown::Settings,
        tbl: &'a ParsedTable,
    ) -> Element<'a, Message>
    where
        'p: 'a,
    {
        let cell_viewer = Self {
            in_table: true,
            ..*self
        };
        let cell_settings = markdown::Settings {
            text_size: 13.5.into(),
            spacing: 4.0.into(),
            ..settings
        };
        let header_settings = markdown::Settings {
            text_size: 13.5.into(),
            spacing: 4.0.into(),
            style: markdown::Style {
                font: font_semibold(),
                ..settings.style
            },
            ..settings
        };

        let bg_card = self.palette.bg_composer;
        let bg_header = self.palette.bg_thought;
        let bg_zebra = mix_color(self.palette.bg_composer, self.palette.bg_thought, 0.42);
        let border_col = self.palette.border;
        let border_sub = self.palette.border_subtle;
        let text_secondary = self.palette.text_secondary;
        let bg_hover = self.palette.bg_hover;

        let total_w: f32 = tbl.col_widths.iter().sum();
        let row_width = if tbl.needs_hscroll {
            Length::Fixed(total_w)
        } else {
            Length::Fill
        };
        let cell_width_for = |ci: usize| -> Length {
            if tbl.needs_hscroll {
                Length::Fixed(tbl.col_widths.get(ci).copied().unwrap_or(140.0))
            } else {
                Length::FillPortion(tbl.col_portions.get(ci).copied().unwrap_or(100))
            }
        };

        let render_cell = |lines: &'a [markdown::Content],
                           col_w: Length,
                           align: TableAlign,
                           st: markdown::Settings,
                           is_header: bool|
         -> Element<'a, Message> {
            let align_x = match align {
                TableAlign::Left => alignment::Horizontal::Left,
                TableAlign::Center => alignment::Horizontal::Center,
                TableAlign::Right => alignment::Horizontal::Right,
            };
            let line_elems: Vec<Element<'a, Message>> = lines
                .iter()
                .map(|c| {
                    let items = c.items();
                    if items.is_empty() {
                        text(" ").size(st.text_size).into()
                    } else if is_header {
                        // Use emphasized color and semibold weight for header cell text.
                        let header_blocks: Vec<Element<'a, Message>> = items
                            .iter()
                            .map(|item| match item {
                                markdown::Item::Paragraph(t) => {
                                    let spans = cell_viewer.styled_spans(
                                        t,
                                        st.style,
                                        st.text_size.0,
                                        true,
                                    );
                                    crate::selectable_text::selectable_rich_text(spans)
                                        .size(st.text_size)
                                        .line_height(text::LineHeight::Relative(
                                            TABLE_CELL_LINE_HEIGHT,
                                        ))
                                        .color(cell_viewer.palette.text_strong)
                                        .selection_color(cell_viewer.palette.bg_active)
                                        .wrapping(text::Wrapping::WordOrGlyph)
                                        .align_x(align_x)
                                        .width(Fill)
                                        .on_link_click(sanitize_link_click)
                                        .into()
                                }
                                other => {
                                    let mut dummy_code_cursor = 0usize;
                                    cell_viewer.render_item(st, other, 0, 0, &mut dummy_code_cursor)
                                }
                            })
                            .collect();
                        column(header_blocks).spacing(4).width(Fill).into()
                    } else {
                        let aligned_viewer = Self {
                            table_align: Some(align_x),
                            ..cell_viewer
                        };
                        let mut dummy_code_cursor = 0usize;
                        aligned_viewer.render_items(st, items, 0, &mut dummy_code_cursor)
                    }
                })
                .collect();

            container(column(line_elems).spacing(4).width(Fill))
                .width(col_w)
                .padding([9, 12])
                .align_x(align_x)
                .into()
        };

        let mut table_col = column![].spacing(0).width(row_width);

        // Header row (11px top radius fits flush inside the outer card's 1px border and 12px radius).
        let header_cells: Vec<Element<'a, Message>> = tbl
            .headers
            .iter()
            .enumerate()
            .map(|(ci, cell_lines)| {
                let w = cell_width_for(ci);
                let align = tbl.alignments.get(ci).copied().unwrap_or(TableAlign::Left);
                render_cell(cell_lines, w, align, header_settings, true)
            })
            .collect();
        let header_row = container(
            row(header_cells)
                .spacing(0)
                .width(row_width)
                .align_y(Alignment::Start),
        )
        .width(row_width)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg_header)),
            border: Border {
                radius: iced::border::Radius {
                    top_left: 11.0,
                    top_right: 11.0,
                    bottom_right: 0.0,
                    bottom_left: 0.0,
                },
                ..Border::default()
            },
            ..container::Style::default()
        });
        table_col = table_col.push(header_row);

        // Divider beneath header row.
        table_col = table_col.push(
            container(space::horizontal())
                .width(row_width)
                .height(Length::Fixed(1.0))
                .style(move |_| container::Style {
                    background: Some(Background::Color(border_col)),
                    ..container::Style::default()
                }),
        );

        // Data rows.
        for (ri, r) in tbl.rows.iter().enumerate() {
            if ri > 0 {
                table_col = table_col.push(
                    container(space::horizontal())
                        .width(row_width)
                        .height(Length::Fixed(1.0))
                        .style(move |_| container::Style {
                            background: Some(Background::Color(border_sub)),
                            ..container::Style::default()
                        }),
                );
            }
            let cells: Vec<Element<'a, Message>> = r
                .iter()
                .enumerate()
                .map(|(ci, cell_lines)| {
                    let w = cell_width_for(ci);
                    let align = tbl.alignments.get(ci).copied().unwrap_or(TableAlign::Left);
                    render_cell(cell_lines, w, align, cell_settings, false)
                })
                .collect();
            let row_bg = if ri % 2 == 1 { bg_zebra } else { bg_card };
            let data_row = container(
                row(cells)
                    .spacing(0)
                    .width(row_width)
                    .align_y(Alignment::Start),
            )
            .width(row_width)
            .style(move |_| container::Style {
                background: Some(Background::Color(row_bg)),
                ..container::Style::default()
            });
            table_col = table_col.push(data_row);
        }

        let table_body: Element<'a, Message> = if tbl.needs_hscroll {
            let scroll_fg = self.palette.text_primary;
            scrollable(table_col)
                .width(Fill)
                .direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::default()
                        .width(5)
                        .scroller_width(5),
                ))
                .style(move |_, status| AppTheme::overflow_scrollable_style_with_fg(scroll_fg, status))
                .into()
        } else {
            table_col.into()
        };

        // Bottom-right copy bar (lazy copy by block index without cloning table source per frame).
        let copy_target = self.copy_target;
        let block_idx = self.block_idx;
        let footer = container(
            row![
                space::horizontal(),
                button(
                    row![
                        Icon::Copy.view(12.0, text_secondary),
                        text(t(self.locale, "Copy table"))
                            .size(11.5)
                            .color(text_secondary),
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::CopyMarkdownTable(copy_target, block_idx))
                .padding([3, 8])
                .style(move |_, status| {
                    let hovered = matches!(status, button::Status::Hovered);
                    button::Style {
                        background: if hovered {
                            Some(Background::Color(bg_hover))
                        } else {
                            None
                        },
                        text_color: text_secondary,
                        border: Border {
                            radius: 6.0.into(),
                            ..Border::default()
                        },
                        ..button::Style::default()
                    }
                }),
            ]
            .align_y(Alignment::Center),
        )
        .padding([4, 8])
        .width(Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg_header)),
            border: Border {
                radius: iced::border::Radius {
                    top_left: 0.0,
                    top_right: 0.0,
                    bottom_right: 11.0,
                    bottom_left: 11.0,
                },
                ..Border::default()
            },
            ..container::Style::default()
        });

        let footer_div = container(space::horizontal())
            .width(Fill)
            .height(Length::Fixed(1.0))
            .style(move |_| container::Style {
                background: Some(Background::Color(border_sub)),
                ..container::Style::default()
            });

        container(column![table_body, footer_div, footer].width(Fill))
            .padding(1.0)
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_card)),
                border: Border {
                    radius: 12.0.into(),
                    width: 1.0,
                    color: border_col,
                },
                ..container::Style::default()
            })
            .into()
    }

    pub(super) fn render_table<'a>(
        &self,
        settings: markdown::Settings,
        columns: &'a [markdown::Column],
        rows: &'a [markdown::Row],
    ) -> Element<'a, Message>
    where
        'p: 'a,
    {
        let cell_viewer = Self {
            in_table: true,
            ..*self
        };
        let table_settings = markdown::Settings {
            text_size: 13.5.into(),
            spacing: 10.0.into(),
            ..settings
        };
        let table_el = markdown::table(&cell_viewer, table_settings, columns, rows);
        let bg = self.palette.bg_composer;
        let border_col = self.palette.border;
        container(table_el)
            .padding([6, 10])
            .width(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg)),
                border: Border {
                    radius: 10.0.into(),
                    width: 1.0,
                    color: border_col,
                },
                ..container::Style::default()
            })
            .into()
    }
}
