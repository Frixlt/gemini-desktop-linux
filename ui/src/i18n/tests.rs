    use super::*;

    #[test]
    fn english_is_native_default_and_fallback() {
        assert_eq!(t(Locale::En, "New chat"), "New chat");
        assert_eq!(t(Locale::En, "Unregistered key"), "Unregistered key");
        assert_eq!(t(Locale::Ru, "New chat"), "Новый чат");
        assert_eq!(t(Locale::Ja, "New chat"), "新しいチャット");
        assert_eq!(Locale::from_lang_tag("en_US.UTF-8"), Locale::En);
        assert_eq!(Locale::from_lang_tag("ru_RU.UTF-8"), Locale::Ru);
        assert_eq!(Locale::from_lang_tag("ko_KR.UTF-8"), Locale::Ko);
        assert_eq!(Locale::from_lang_tag("fr_FR.UTF-8"), Locale::En);
    }

    #[test]
    fn browser_and_window_strings_translate_to_russian() {
        assert_eq!(t(Locale::Ru, "Ask Gemini"), "Спросить Gemini");
        assert_eq!(t(Locale::Ru, "Speak to Window"), "Речь с экраном");
        assert_eq!(t(Locale::Ru, "Voice + screen live mode"), "Голос + снимок экрана");
        assert_eq!(t(Locale::Ru, "Browser"), "Браузер");
        assert_eq!(t(Locale::Ru, "Preferred browser"), "Предпочитаемый браузер");
        assert_eq!(t(Locale::Ru, "Browser permissions"), "Разрешения браузера");
        assert_eq!(t(Locale::Ru, "Always allow"), "Всегда разрешать");
        assert_eq!(t(Locale::Ru, "Ask every time"), "Спрашивать каждый раз");
        assert_eq!(t(Locale::Ru, "Disabled"), "Отключено");
        assert_eq!(t(Locale::Ru, "Auto (system default)"), "Авто (системный)");
        assert_eq!(t(Locale::Ru, "Installed"), "Установлен");
        assert_eq!(t(Locale::Ru, "Not installed"), "Не найден");
        assert_eq!(
            t(Locale::Ru, "Choose which browser Gemini launches for web tasks (Chrome, Firefox, Zen, etc.)."),
            "Выберите, какой браузер Gemini будет запускать для веб-задач (Chrome, Firefox, Zen и др.)."
        );
        assert_eq!(
            t(Locale::Ru, "Choose whether Gemini should ask before opening the browser for tasks."),
            "Выберите, должен ли Gemini запрашивать разрешение перед открытием браузера для задач."
        );
        assert_eq!(t(Locale::En, "Preferred browser"), "Preferred browser");
    }

    #[test]
    fn i18n_ru_and_lookup_key_parity() {
        use std::collections::BTreeSet;

        fn extract_keys(src: &str) -> Vec<String> {
            src.lines()
                .filter_map(|line| {
                    let trimmed = line.trim_start();
                    let rest = trimmed.strip_prefix('"')?;
                    let mut key = String::new();
                    let mut chars = rest.chars().peekable();
                    while let Some(c) = chars.next() {
                        if c == '\\' {
                            if let Some(next) = chars.next() {
                                key.push('\\');
                                key.push(next);
                            }
                        } else if c == '"' {
                            let after = chars.collect::<String>();
                            if after.trim_start().starts_with("=>") {
                                return Some(key);
                            }
                            return None;
                        } else {
                            key.push(c);
                        }
                    }
                    None
                })
                .collect()
        }

        let i18n_src = concat!(include_str!("lookup_1.rs"), "\n", include_str!("lookup_2.rs"));
        let lookup_keys_vec = extract_keys(i18n_src);

        let ru_src = concat!(include_str!("../i18n_ru/part_1.rs"), "\n", include_str!("../i18n_ru/part_2.rs"));
        let ru_keys_vec = extract_keys(ru_src);

        let lookup_keys: BTreeSet<&str> = lookup_keys_vec.iter().map(String::as_str).collect();
        let ru_keys: BTreeSet<&str> = ru_keys_vec.iter().map(String::as_str).collect();

        assert_eq!(
            lookup_keys_vec.len(),
            lookup_keys.len(),
            "duplicate keys in i18n.rs::lookup()"
        );
        assert_eq!(
            ru_keys_vec.len(),
            ru_keys.len(),
            "duplicate keys in i18n_ru.rs"
        );

        let only_in_ru: Vec<&&str> = ru_keys.difference(&lookup_keys).collect();
        let only_in_i18n: Vec<&&str> = lookup_keys.difference(&ru_keys).collect();
        assert!(
            only_in_ru.is_empty() && only_in_i18n.is_empty(),
            "i18n key mismatch:\n  only in i18n_ru.rs: {only_in_ru:?}\n  only in i18n.rs: {only_in_i18n:?}"
        );

        for key in &ru_keys {
            assert!(
                crate::i18n_ru::lookup_ru(key).is_some(),
                "lookup_ru missing key: {key:?}"
            );
            assert!(lookup(key).is_some(), "lookup missing key: {key:?}");
        }
    }
