use super::*;
#[cfg(test)]
mod composer_height_tests {
    use super::{estimate_composer_visual_lines, format_duration_human};
    use crate::i18n::Locale;
    use iced::widget::text_editor;

    #[test]
    fn wraps_long_single_paragraph_and_caps_at_max_lines() {
        let empty = text_editor::Content::new();
        assert_eq!(estimate_composer_visual_lines(&empty, 640.0, 15), 1);

        let short = text_editor::Content::with_text("Привет, как дела?");
        assert_eq!(estimate_composer_visual_lines(&short, 640.0, 15), 1);

        let long_ru = "деформации и т.д. и кстати когда рука сгибается в локте до конца проверь покадрово на каждом углу ".repeat(12);
        let wrapped = text_editor::Content::with_text(&long_ru);
        let lines = estimate_composer_visual_lines(&wrapped, 640.0, 15);
        assert!(lines >= 10, "expected >= 10 wrapped lines, got {lines}");
        assert!(lines <= 15, "expected <= 15 capped lines, got {lines}");

        let huge = text_editor::Content::with_text(
            &"очень длинный промпт без переносов строки ".repeat(80),
        );
        assert_eq!(estimate_composer_visual_lines(&huge, 640.0, 15), 15);
    }

    #[test]
    fn formats_work_durations_across_locales() {
        assert_eq!(format_duration_human(34_200, Locale::Ru), "34 с");
        assert_eq!(format_duration_human(648_000, Locale::Ru), "10 мин 48 с");
        assert_eq!(format_duration_human(34_200, Locale::En), "34s");
        assert_eq!(format_duration_human(648_000, Locale::En), "10m 48s");
    }
}
