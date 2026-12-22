#![allow(unused_imports)]
use super::*;
use iced::widget::column;

impl App {
    pub(super) fn view_schedules_recommended(&self) -> Element<'_, Message> {
        let loc = self.locale;
        let pal = &self.palette;
        let bg_composer = pal.bg_composer;
        let bg_hover = pal.bg_hover;
        let bg_chip = pal.bg_chip;
        let border_subtle = pal.border_subtle;
        let text_primary = pal.text_primary;
        let text_strong = pal.text_strong;
        let text_secondary = pal.text_secondary;
        let text_muted = pal.text_muted;
        // Official 1:1 `Recommended` single grouped card
        let mut rec_section = column![
            text(t(loc, "Suggested"))
                .size(13.5)
                .font(font_medium())
                .color(text_secondary),
        ]
        .spacing(8);

        if self.recommended_schedules.is_empty() {
            if self.schedules_loading {
                rec_section = rec_section.push(crate::loading::schedules_list(
                    pal,
                    self.loading_phase,
                    3,
                    0.20,
                ));
            } else {
                rec_section = rec_section.push(
                    container(
                        text(t(loc, "No recommended schedules available."))
                            .size(12.5)
                            .color(text_muted),
                    )
                    .padding(18)
                    .width(Fill)
                    .style(move |_| group_card_style(bg_composer, border_subtle)),
                );
            }
        } else {
            let mut rec_rows = column![].spacing(0);
            for (idx, rec) in self.recommended_schedules.iter().enumerate() {
                if idx > 0 {
                    rec_rows = rec_rows.push(thin_divider(border_subtle));
                }
                let raw_desc = if !rec.description.is_empty() {
                    rec.description.as_str()
                } else {
                    rec.prompt.as_str()
                };
                let (rec_title, rec_desc) =
                    localize_recommended_schedule(loc, &rec.title, raw_desc);
                rec_rows = rec_rows.push(
                    container(
                        row![
                            column![
                                text(rec_title)
                                    .size(14.5)
                                    .font(font_medium())
                                    .color(text_strong),
                                text(truncate_single_line(rec_desc, 96))
                                    .size(12.5)
                                    .color(text_secondary)
                                    .wrapping(text::Wrapping::WordOrGlyph),
                            ]
                            .spacing(3)
                            .width(Fill),
                            button(container(Icon::Plus.view(16.0, text_primary)).center(Fill))
                                .on_press(Message::AddRecommendedSchedule(
                                    rec.id.clone(),
                                    rec.title.clone(),
                                    rec.description.clone(),
                                    rec.prompt.clone(),
                                ))
                                .padding(0)
                                .width(Length::Fixed(34.0))
                                .height(Length::Fixed(34.0))
                                .style(move |_, status| {
                                    let h = matches!(status, button::Status::Hovered);
                                    button::Style {
                                        background: Some(Background::Color(if h {
                                            bg_hover
                                        } else {
                                            bg_chip
                                        })),
                                        text_color: text_primary,
                                        border: Border {
                                            radius: 17.0.into(),
                                            ..Border::default()
                                        },
                                        ..button::Style::default()
                                    }
                                }),
                        ]
                        .spacing(12)
                        .align_y(Alignment::Center),
                    )
                    .padding([14, 18])
                    .width(Fill),
                );
            }
            rec_section = rec_section.push(
                container(rec_rows)
                    .width(Fill)
                    .style(move |_| group_card_style(bg_composer, border_subtle)),
            );
        }

        rec_section.into()
    }
}

pub(super) fn localize_recommended_schedule<'a>(
    locale: Locale,
    title: &'a str,
    desc: &'a str,
) -> (&'a str, &'a str) {
    match locale {
        Locale::En => (title, desc),
        Locale::Ko => crate::i18n::ko_recommended_schedule(title.trim()).unwrap_or((title, desc)),
        Locale::Ja => match title.trim() {
            "Organize my subscriptions" => (
                "サブスクリプションを整理",
                "毎週 Gmail を確認して、解約候補のサブスクリプションを提案して。",
            ),
            "Recommend wellness tips" => (
                "ウェルネスのヒントを提案",
                "最新の健康研究をもとに週間ウェルネス情報を要約して。",
            ),
            "Recommend local events" => (
                "地域のイベントをおすすめ",
                "関心に合った地域のイベントを探してカレンダーに追加して。",
            ),
            "Draft email responses" => (
                "メール返信の下書きを作成",
                "受信トレイの新着メールを確認・要約し、返信の下書きを作成して。",
            ),
            "Create a work progress report" => (
                "業務進捗レポートを作成",
                "Calendar と Gmail のアクティビティをもとに日次サマリーを作成して。",
            ),
            _ => (title, desc),
        },
        Locale::Zh => match title.trim() {
            "Organize my subscriptions" => (
                "整理我的订阅",
                "每周检查我的 Gmail，推荐可以退订的订阅服务。",
            ),
            "Recommend wellness tips" => (
                "推荐健康生活建议",
                "根据最新健康研究总结每周健康养生要点。",
            ),
            "Recommend local events" => (
                "推荐本地活动",
                "查找符合我兴趣的本地活动，并添加到我的日程中。",
            ),
            "Draft email responses" => (
                "起草邮件回复",
                "查看收件箱中的新邮件，总结要点并起草回复。",
            ),
            "Create a work progress report" => (
                "生成工作进度报告",
                "根据我的日历和 Gmail 活动生成每日工作摘要。",
            ),
            _ => (title, desc),
        },
        Locale::Ru => match title.trim() {
            "Organize my subscriptions" => (
                "Управление подписками",
                "Еженедельно проверяй Gmail и предлагай подписки, от которых стоит отписаться.",
            ),
            "Recommend wellness tips" => (
                "Советы по здоровью",
                "Еженедельно подбирай полезные советы по здоровью на основе свежих исследований.",
            ),
            "Recommend local events" => (
                "Местные события",
                "Находи интересные мероприятия рядом со мной и добавляй их в расписание.",
            ),
            "Draft email responses" => (
                "Черновики ответов на письма",
                "Проверяй новые письма во входящих, делай сводку и готовь черновики ответов.",
            ),
            "Daily work summary" => (
                "Ежедневная рабочая сводка",
                "Составляй ежедневную сводку задач по моему календарю и письмам в Gmail.",
            ),
            _ => (title, desc),
        },
    }
}
