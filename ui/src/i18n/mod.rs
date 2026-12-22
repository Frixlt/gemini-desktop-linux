#![allow(unused_imports)]
mod lookup_1;
mod lookup_2;
#[cfg(test)]
mod tests;

use std::env;

/// User-selected UI language preference (`system`, `en`, `ru`, `ko`, `ja`, `zh`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LanguagePref {
    #[default]
    System,
    En,
    Ru,
    Ko,
    Ja,
    Zh,
}

/// Active resolved locale used for UI rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locale {
    En,
    Ru,
    Ko,
    Ja,
    Zh,
}

impl LanguagePref {
    pub const ALL: [Self; 6] = [
        Self::System,
        Self::En,
        Self::Ru,
        Self::Ko,
        Self::Ja,
        Self::Zh,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::En => "en",
            Self::Ru => "ru",
            Self::Ko => "ko",
            Self::Ja => "ja",
            Self::Zh => "zh",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "en" | "en-us" | "en_us" | "en-gb" | "en_gb" => Self::En,
            "ru" | "ru-ru" | "ru_ru" => Self::Ru,
            "ko" | "ko-kr" | "ko_kr" => Self::Ko,
            "ja" | "ja-jp" | "ja_jp" | "jp" => Self::Ja,
            "zh" | "zh-cn" | "zh_cn" | "zh-hans" | "zh_hans" | "zh-sg" | "zh_sg" | "zh-tw"
            | "zh_tw" | "zh-hk" | "zh_hk" | "zh-hant" | "zh_hant" => Self::Zh,
            _ => Self::System,
        }
    }

    pub fn resolve(self) -> Locale {
        match self {
            Self::En => Locale::En,
            Self::Ru => Locale::Ru,
            Self::Ko => Locale::Ko,
            Self::Ja => Locale::Ja,
            Self::Zh => Locale::Zh,
            Self::System => Locale::from_env(),
        }
    }

    pub fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::System => t(locale, "System"),
            Self::En => "English",
            Self::Ru => "Русский",
            Self::Ko => "한국어",
            Self::Ja => "日本語",
            Self::Zh => "中文",
        }
    }
}

impl Locale {
    /// Detect system locale from environment variables (`LC_ALL`, `LC_MESSAGES`, `LANG`).
    /// Defaults to English (`Locale::En`).
    pub fn from_env() -> Self {
        for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(val) = env::var(key) {
                let trimmed = val.trim();
                if trimmed.is_empty()
                    || trimmed.eq_ignore_ascii_case("C")
                    || trimmed.eq_ignore_ascii_case("POSIX")
                {
                    continue;
                }
                return Self::from_lang_tag(trimmed);
            }
        }
        Self::En
    }

    pub fn from_lang_tag(tag: &str) -> Self {
        let lower = tag.trim().to_ascii_lowercase();
        if lower.starts_with("ru") {
            Self::Ru
        } else if lower.starts_with("ko") {
            Self::Ko
        } else if lower.starts_with("ja") {
            Self::Ja
        } else if lower.starts_with("zh") {
            Self::Zh
        } else {
            Self::En
        }
    }
}

/// Translate a native English UI string into the active locale.
/// When `Locale::En` is active, returns `en` directly with zero allocation.
pub fn t(locale: Locale, en: &str) -> &str {
    match locale {
        Locale::En => en,
        Locale::Ru => crate::i18n_ru::lookup_ru(en).unwrap_or(en),
        Locale::Ko => lookup(en).map_or(en, |(ko, _, _)| ko),
        Locale::Ja => lookup(en).map_or(en, |(_, ja, _)| ja),
        Locale::Zh => lookup(en).map_or(en, |(_, _, zh)| zh),
    }
}

/// Optional `(한국어, 日本語, 简体中文)` translation table keyed by native English strings.
fn lookup(en: &str) -> Option<(&'static str, &'static str, &'static str)> {
    lookup_1::lookup_part_1(en).or_else(|| lookup_2::lookup_part_2(en))
}


/// Localize canonical English theme names for optional UI languages.
pub fn localize_theme_name(locale: crate::i18n::Locale, name: &str) -> String {
    match locale {
        Locale::En => name.to_string(),
        Locale::Ru => name
            .replace("Light (Manual)", "Светлая (вручную)")
            .replace("Dark (Manual)", "Тёмная (вручную)")
            .replace("System · Dark", "Системная · Тёмная")
            .replace("System · Light", "Системная · Светлая")
            .replace(" · Dark", " · Тёмная")
            .replace(" · Light", " · Светлая"),
        Locale::Ko => name
            .replace("Light (Manual)", "라이트 (수동)")
            .replace("Dark (Manual)", "다크 (수동)")
            .replace("System · Dark", "시스템 · 다크")
            .replace("System · Light", "시스템 · 라이트")
            .replace(" · Dark", " · 다크")
            .replace(" · Light", " · 라이트"),
        Locale::Ja => name
            .replace("Light (Manual)", "ライト (手動)")
            .replace("Dark (Manual)", "ダーク (手動)")
            .replace("System · Dark", "システム · ダーク")
            .replace("System · Light", "システム · ライト")
            .replace(" · Dark", " · ダーク")
            .replace(" · Light", " · ライト"),
        Locale::Zh => name
            .replace("Light (Manual)", "浅色 (手动)")
            .replace("Dark (Manual)", "深色 (手动)")
            .replace("System · Dark", "系统 · 深色")
            .replace("System · Light", "系统 · 浅色")
            .replace(" · Dark", " · 深色")
            .replace(" · Light", " · 浅色"),
    }
}

/// Localize usage bucket labels from canonical English (or legacy localized) labels.
pub fn localize_usage_bucket(locale: crate::i18n::Locale, label: &str) -> &str {
    let trimmed = label.trim();
    match (locale, trimmed) {
        (Locale::En, "Weekly limit" | "주간 한도") => "Weekly limit",
        (Locale::En, "Current usage" | "현재 사용량") => "Current usage",
        (Locale::En, "Usage limit" | "Usage limits" | "사용량 한도") => "Usage limit",
        (Locale::Ru, "Weekly limit" | "주간 한도") => "Недельный лимит",
        (Locale::Ru, "Current usage" | "현재 사용량") => "Текущее использование",
        (Locale::Ru, "Usage limit" | "Usage limits" | "사용량 한도") => "Лимит использования",
        (Locale::Ko, "Weekly limit" | "주간 한도") => "주간 한도",
        (Locale::Ko, "Current usage" | "현재 사용량") => "현재 사용량",
        (Locale::Ko, "Usage limit" | "Usage limits" | "사용량 한도") => "사용량 한도",
        (Locale::Ja, "Weekly limit" | "주간 한도") => "週間上限",
        (Locale::Ja, "Current usage" | "현재 사용량") => "現在の使用量",
        (Locale::Ja, "Usage limit" | "Usage limits" | "사용량 한도") => "使用量上限",
        (Locale::Zh, "Weekly limit" | "주간 한도") => "每周限额",
        (Locale::Zh, "Current usage" | "현재 사용량") => "当前使用量",
        (Locale::Zh, "Usage limit" | "Usage limits" | "사용량 한도") => "使用限额",
        _ => label,
    }
}

pub fn is_weekly_bucket_label(lower_label: &str) -> bool {
    lower_label.contains("week")
        || lower_label.contains("недел")
        || lower_label.contains("주간")
        || lower_label.contains("週間")
        || lower_label.contains("每周")
}

pub fn is_web_search_label(s: &str) -> bool {
    s == "웹 검색 중"
}

pub fn strip_localized_branch_prefix(s: &str) -> Option<&str> {
    s.strip_prefix("분기 • ")
}

pub fn ko_usage_ring_labels() -> (&'static str, &'static str, &'static str) {
    ("5시간 한도", "주간 한도", "소진됨")
}

pub fn ko_recommended_schedule(en_title: &str) -> Option<(&'static str, &'static str)> {
    Some(match en_title {
        "Organize my subscriptions" => (
            "내 구독 관리",
            "매주 Gmail을 확인하고 해지할 만한 구독 서비스를 추천해 줘.",
        ),
        "Recommend wellness tips" => (
            "웰니스 팁 추천하기",
            "최신 건강 연구를 기반으로 한 주간 웰니스 관련 정보를 요약해 줘.",
        ),
        "Recommend local events" => (
            "지역 행사 추천하기",
            "내 관심분야에 맞는 지역 행사를 찾아서 내 일정에 추가해 줘.",
        ),
        "Draft email responses" => (
            "이메일 답장 초안 작성하기",
            "받은편지함에서 새 이메일을 확인하고 요약한 후 답장 초안을 작성해 줘.",
        ),
        "Create a work progress report" => (
            "업무 진행 상황 보고서 만들기",
            "내 Calendar 및 Gmail 활동을 바탕으로 일일 요약을 작성해 줘.",
        ),
        _ => return None,
    })
}

pub fn ko_fmt1(key: &str, a: &str) -> String {
    match key {
        "running_tool" => format!("도구 실행 중: {a}"),
        "responding" => format!("{a} · 응답 생성 중..."),
        "canvas_lines" => format!("Canvas · {a}줄"),
        "running" => format!("실행 중: {a}"),
        "pct_left" => format!("{a}% 남음"),
        "pct_used_short" => format!("{a}% 사용"),
        "pct_used" => format!("{a}% 사용됨"),
        "seconds" => format!("{a}초"),
        "tools_used" => format!("도구 {a}건 사용"),
        "remote_idle" => format!("{a}원격 대기 중"),
        "remote_off" => format!("{a}원격 제어 꺼짐"),
        "remote_active_tools" => format!("원격 활성 · 도구 {a}개"),
        "sources_count" => format!("출처 {a}개"),
        "gem_help_prompt" => format!("{a} 역할로 어떤 도움을 받을 수 있는지 예시를 알려 주세요."),
        "reset_m" => format!("약 {a}분 후 초기화"),
        "nb_prompt_no_notes" => format!("[노트북: {a}] 첨부된 소스 자료를 분석하고 핵심 내용을 요약해 주세요."),
        "nb_attached_toast" => format!("노트북 '{a}' 소스가 채팅에 연결되었습니다"),
        "files_attached" => format!("파일 {a}개 첨부됨"),
        "dispatching_remote" => format!("{a}에 원격 태스크를 전달하는 중..."),
        "max_attachments" => format!("파일은 최대 {a}개까지 첨부할 수 있습니다"),
        _ => a.to_string(),
    }
}

pub fn ko_fmt2(key: &str, a: &str, b: &str) -> String {
    match key {
        "canvas_lang_lines" => format!("Canvas · {a} · {b}줄"),
        "show_more_total" => format!("{a}개 더 보기 (전체 {b})"),
        "tools_blocked" => format!("도구 {a}건 · 정책 차단 {b}건"),
        "remote_connected_tools" => format!("{a}원격 연결됨 · 도구 {b}개"),
        "notebook_sources" => format!("소스 파일 (서버 {a}개 / 로컬 {b}개)"),
        "reset_dh" => format!("약 {a}일 {b}시간 후 초기화"),
        "reset_hm" => format!("약 {a}시간 {b}분 후 초기화"),
        "nb_prompt_with_notes" => format!("[노트북: {a}]
메모 컨텍스트:
{b}

위 메모와 첨부 소스를 바탕으로 핵심을 정리하고 질문할 준비를 해 주세요."),
        "month_day" => format!("{a}월 {b}일"),
        _ => format!("{a} {b}"),
    }
}

pub fn ko_fmt3(key: &str, a: &str, b: &str, c: &str) -> String {
    match key {
        "daemon_stats" => format!("등록 도구 {a}개 · 활성 세션 {b}개 · Punctual {c}"),
        "img_gen_prompt" => format!("다음 설명으로 고품질 이미지를 생성해 주세요.
- 스타일: {a}
- 화면 비율: {b}
- 설명: {c}"),
        "gif_gen_prompt" => format!("다음 장면으로 GIF 애니메이션을 생성해 주세요.
- 형식: GIF
- 화면 비율: {a}
- 길이: {b}
- 장면 설명: {c}"),
        "vid_gen_prompt" => format!("다음 장면으로 동영상을 생성해 주세요.
- 화면 비율: {a}
- 길이: {b}
- 장면 설명: {c}"),
        "year_month_day" => format!("{a}년 {b}월 {c}일"),
        _ => format!("{a} {b} {c}"),
    }
}

