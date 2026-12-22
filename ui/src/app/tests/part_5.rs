#![allow(unused_imports)]
use super::*;

#[test]
fn 로딩_가시성_판별_및_완료_오류시_즉시_해제() {
    use super::{
        ActiveSection, BotsResponse, ChatMessage, GeneratedImage, HealthResponse, LibraryEntry,
        LibraryResponse, ListConversationsResponse, ListSkillsResponse, ModelsResponse,
        NotebooksResponse, Role, SchedulesResponse, UsageInfo, markdown_view,
    };
    use iced::window;

    let (mut app, _) = App::new(true);
    // 창이 트레이로 숨겨져 있으면 어떤 로딩 플래그가 켜져 있어도 프레임 구독 금지
    assert!(app.daemon_connecting);
    assert!(app.conversations_loading);
    assert!(!app.is_loading_visible());

    // 창을 열면 초기 데몬 연결·대화 목록 로딩 때문에 활성
    let win_id = window::Id::unique();
    app.main_window = Some(win_id);
    assert!(app.is_loading_visible());

    // 오류 응답이 와도 로딩 플래그는 즉시 해제되어 유휴 리소스 0으로 복귀
    let _ = app.update(Message::HealthLoaded(Err("down".into())));
    let _ = app.update(Message::ConversationsLoaded(Err("fail".into())));
    assert!(!app.daemon_connecting);
    assert!(!app.conversations_loading);
    assert!(
        !app.is_loading_visible(),
        "초기 연결·목록 로딩 오류 후에는 애니메이션 구독이 즉시 꺼져야 함"
    );

    // 비활성 섹션의 로딩 플래그(bots/notebooks/schedules/usage/models)는 현재 Chat 화면에서 구독을 켜지 않음
    assert!(app.bots_loading);
    assert!(app.notebooks_loading);
    assert!(app.schedules_loading);
    assert!(app.usage_loading);
    assert!(app.models_loading);
    assert!(!app.is_loading_visible());

    // 1) Chat 이력 로딩 + 새로고침
    app.loading_history = true;
    assert!(app.is_main_content_loading());
    assert!(app.is_loading_visible());
    app.loading_history = false;
    app.refreshing_conversation = true;
    assert!(!app.is_main_content_loading());
    app.refreshing_conversation = false;
    assert!(!app.is_loading_visible());

    // 2) 스트리밍 본문 대기 중 -> 본문 도착 시 즉시 해제
    app.is_streaming = true;
    app.messages
        .push(ChatMessage::model(String::new(), String::new(), String::new()));
    assert!(app.is_loading_visible());
    app.messages[0].raw_text = "첫 토큰".into();
    assert!(!app.is_loading_visible());
    app.is_streaming = false;

    // 3) 채팅 내 생성 이미지 inflight -> 완료/오류 시 해제
    let img_url = "https://example.com/gen.png".to_string();
    let img_key = markdown_view::generated_image_cache_key(&img_url);
    app.messages[0].generated_images.push(GeneratedImage {
        url: img_url,
        title: "t".into(),
        placeholder_id: String::new(),
    });
    app.inflight_image_keys.insert(img_key.clone());
    assert!(app.is_loading_visible());
    let _ = app.update(Message::LibraryImageLoaded(img_key, Err("404".into())));
    assert!(!app.is_loading_visible());

    // 4) 섹션별 로딩 켜짐 및 응답(Ok/Err) 해제
    let _ = app.update(Message::SwitchSection(ActiveSection::Library));
    assert!(app.is_main_content_loading());
    assert!(app.is_loading_visible());
    let lib_img: LibraryEntry = serde_json::from_str(
        r#"{"id":"img_1","kind":"image","title":"Img","url":"https://example.com/1.png"}"#,
    )
    .unwrap();
    let _ = app.update(Message::LibraryLoaded(Ok(LibraryResponse {
        items: vec![lib_img],
    })));
    // preload_library_images가 img_1을 inflight에 등록 -> 로딩 완료 시 해제
    assert!(app.is_loading_visible());
    let _ = app.update(Message::LibraryImageLoaded("img_1".into(), Err("err".into())));
    assert!(!app.is_loading_visible());

    let _ = app.update(Message::SwitchSection(ActiveSection::Schedules));
    assert!(app.is_loading_visible());
    let _ = app.update(Message::SchedulesLoaded(Ok(SchedulesResponse {
        schedules: Vec::new(),
        recommended: Vec::new(),
    })));
    assert!(!app.is_loading_visible());
    app.running_schedule_id = Some("s1".into());
    assert!(app.is_loading_visible());
    app.running_schedule_id = None;
    assert!(!app.is_loading_visible());

    let _ = app.update(Message::SwitchSection(ActiveSection::Notebooks));
    assert!(app.is_loading_visible());
    let _ = app.update(Message::NotebooksLoaded(Ok(NotebooksResponse {
        notebooks: Vec::new(),
    })));
    assert!(!app.is_loading_visible());

    let _ = app.update(Message::SwitchSection(ActiveSection::GemsHub));
    assert!(app.is_loading_visible());
    let _ = app.update(Message::BotsLoaded(Ok(BotsResponse {
        bots: Vec::new(),
    })));
    assert!(!app.is_loading_visible());

    let _ = app.update(Message::SwitchSection(ActiveSection::UsageLimits));
    assert!(app.is_loading_visible());
    let _ = app.update(Message::UsageLoaded(Ok(UsageInfo {
        buckets: vec![
            crate::ipc::UsageBucket {
                bucket_type: 2,
                label: "주간 한도".into(),
                used_ratio: 0.05,
                ..crate::ipc::UsageBucket::default()
            },
            crate::ipc::UsageBucket {
                bucket_type: 1,
                label: "현재 사용량".into(),
                used_ratio: 0.02,
                ..crate::ipc::UsageBucket::default()
            },
        ],
        ..UsageInfo::default()
    })));
    assert!(!app.is_loading_visible());
    let bucket_types: Vec<i32> = app
        .usage_info
        .as_ref()
        .unwrap()
        .buckets
        .iter()
        .map(|b| b.bucket_type)
        .collect();
    assert_eq!(bucket_types, vec![1, 2]);

    let _ = app.update(Message::SwitchSection(ActiveSection::Personalize));
    let _ = app.update(Message::SetPersonalizeTab("skills".into()));
    assert!(app.is_loading_visible());
    let _ = app.update(Message::SkillsLoaded(Ok(ListSkillsResponse::default())));
    assert!(!app.is_loading_visible());

    // 5) 모델 팝오버·검색 모달·설정 모달
    let _ = app.update(Message::SwitchSection(ActiveSection::Chat));
    app.model_menu_open = true;
    assert!(app.is_loading_visible());
    let _ = app.update(Message::ModelsLoaded(Ok(ModelsResponse {
        mode_picker_title: String::new(),
        tier: String::new(),
        models: Vec::new(),
    })));
    assert!(!app.is_loading_visible());
    app.model_menu_open = false;

    app.search_modal_open = true;
    app.search_loading = true;
    assert!(app.is_loading_visible());
    app.search_modal_open = false;
    assert!(!app.is_loading_visible());
    app.search_loading = false;

    app.settings_modal_open = true;
    app.remote_busy = true;
    assert!(app.is_loading_visible());
    app.remote_busy = false;
    assert!(!app.is_loading_visible());

    // HealthLoaded(Ok) 정상 연결 확인
    app.daemon_connecting = true;
    assert!(app.is_loading_visible());
    let _ = app.update(Message::HealthLoaded(Ok(HealthResponse {
        ok: true,
        device_name: "host".into(),
        device_id: String::new(),
    })));
    assert!(!app.daemon_connecting);
    assert!(!app.is_loading_visible());
    let _ = app.update(Message::ConversationsLoaded(Ok(ListConversationsResponse {
        conversations: Vec::new(),
        next_page_token: String::new(),
    })));
    assert!(!app.is_loading_visible());
    assert_eq!(app.messages[0].role, Role::Model);
}

#[test]
fn 로딩_프레임_위상_진행_및_중단후_재시작() {
    use std::time::{Duration, Instant};

    let (mut app, _) = App::new(true);
    let t0 = Instant::now();

    let _ = app.update(Message::LoadingFrame(t0));
    assert!((app.loading_phase - 0.0).abs() < 1e-4);

    let _ = app.update(Message::LoadingFrame(t0 + Duration::from_millis(400)));
    assert!(
        app.loading_phase > 0.25 && app.loading_phase < 0.30,
        "400ms 경과 위상={}",
        app.loading_phase
    );

    // 500ms 이상 멈췄다 재개되면 주기를 0부터 새로 시작
    let _ = app.update(Message::LoadingFrame(t0 + Duration::from_millis(1200)));
    assert!(
        (app.loading_phase - 0.0).abs() < 1e-4,
        "500ms 이상 공백 후 재개 시 위상이 0으로 초기화되어야 함"
    );
}

#[test]
fn 로딩_상태별_전체_뷰_라이트_다크_렌더_검증() {
    use super::{ActiveSection, AppTheme, ChatMessage, ThemeMode};
    use iced::window;

    let win_id = window::Id::unique();
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        let (mut app, _) = App::new(true);
        app.main_window = Some(win_id);
        app.set_palette(AppTheme::load_with_mode(mode, mode == ThemeMode::Dark));
        app.loading_phase = 0.42;

        // 초기 연결 중 + 사이드바 목록 로딩 + 채팅 이력 스켈레톤
        app.loading_history = true;
        let _ = app.view(win_id);

        // 스트리밍 대기 미니 스피너
        app.loading_history = false;
        app.is_streaming = true;
        app.messages
            .push(ChatMessage::model(String::new(), String::new(), String::new()));
        let _ = app.view(win_id);
        app.is_streaming = false;

        // 각 대형 섹션 스켈레톤
        for sec in [
            ActiveSection::Library,
            ActiveSection::Schedules,
            ActiveSection::Notebooks,
            ActiveSection::GemsHub,
            ActiveSection::Gem("missing_bot".into()),
            ActiveSection::UsageLimits,
            ActiveSection::Personalize,
        ] {
            app.active_section = sec;
            app.library_loading = true;
            app.schedules_loading = true;
            app.notebooks_loading = true;
            app.bots_loading = true;
            app.usage_loading = true;
            app.personalize_tab = "skills".into();
            app.skills_loading = true;
            let _ = app.view(win_id);
        }

        // 검색 모달 · 설정 모달 · 모델 팝오버 로딩 렌더
        app.active_section = ActiveSection::Chat;
        app.search_modal_open = true;
        app.search_loading = true;
        let _ = app.view(win_id);
        app.search_modal_open = false;

        app.settings_modal_open = true;
        app.remote_busy = true;
        let _ = app.view(win_id);
        app.settings_modal_open = false;

        app.model_menu_open = true;
        app.models_loading = true;
        let _ = app.view(win_id);
    }
}

#[test]
fn 클립보드_이미지_첨부_및_텍스트_폴백_동작() {
    use super::ActiveSection;
    let (mut app, _) = App::new(true);
    assert!(app.can_paste_clipboard_image_globally());
    app.search_modal_open = true;
    assert!(!app.can_paste_clipboard_image_globally());
    app.search_modal_open = false;
    app.active_section = ActiveSection::Library;
    assert!(!app.can_paste_clipboard_image_globally());
    app.active_section = ActiveSection::Chat;
    assert!(app.can_paste_clipboard_image_globally());

    let img_path = std::env::temp_dir().join("gemini-clipboard-test-unit.png");
    let _ = std::fs::write(&img_path, b"\x89PNG\r\n\x1a\n");
    let _ = app.update(Message::ClipboardImageRead {
        result: Ok(Some(img_path.clone())),
        fallback_to_editor: true,
    });
    assert_eq!(app.attached_files, vec![img_path.clone()]);
    let _ = std::fs::remove_file(&img_path);
    assert!(app.toast.is_some());

    let _ = app.update(Message::ClipboardTextPasted(Some("hello @skill".into())));
    assert_eq!(app.composer.text().trim(), "hello @skill");
    assert!(app.composer_has_text);
    assert_eq!(app.mention_query.as_deref(), Some("skill"));
}

