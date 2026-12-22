#![allow(unused_imports)]
use super::*;

#[test]
fn 태스크_모드로_시작_설정은_켤_때와_새_채팅에만_적용된다() {
    let prefs = |on: bool| {
        Message::PreferencesLoaded(Ok(UIPreferences {
            start_in_task_mode: on,
            ..Default::default()
        }))
    };

    // 꺼져 있으면 예전 그대로: 채팅으로 켜지고, 새 채팅은 쓰던 모드를 따른다.
    let (mut app, _) = App::new(true);
    let _ = app.update(prefs(false));
    assert!(app.composer_mode == ComposerMode::Chat);
    let _ = app.update(Message::SetComposerMode(ComposerMode::Task));
    let _ = app.update(Message::NewChat);
    assert!(app.composer_mode == ComposerMode::Task);

    // 켜져 있으면 태스크로 켜진다. 기존 대화는 채팅으로 열고, 새 채팅은 다시 태스크다.
    let (mut app, _) = App::new(true);
    let _ = app.update(prefs(true));
    assert!(app.composer_mode == ComposerMode::Task);
    let _ = app.update(Message::SelectConversation("c_1".into(), "대화".into()));
    assert!(app.composer_mode == ComposerMode::Chat);
    let _ = app.update(Message::NewChat);
    assert!(app.composer_mode == ComposerMode::Task);

    // 직접 채팅으로 바꾼 뒤 데몬에 다시 붙어 설정을 또 읽어도 모드를 바꾸지 않는다.
    let _ = app.update(Message::SetComposerMode(ComposerMode::Chat));
    let _ = app.update(prefs(true));
    assert!(app.composer_mode == ComposerMode::Chat);

    // 설정이 늦게 도착했을 때 이미 연 대화는 건드리지 않는다.
    let (mut app, _) = App::new(true);
    let _ = app.update(Message::SelectConversation("c_1".into(), "대화".into()));
    let _ = app.update(prefs(true));
    assert!(app.composer_mode == ComposerMode::Chat);

    // 설정 화면에서 켜면 비어 있는 새 채팅에는 바로 적용된다.
    let (mut app, _) = App::new(true);
    let _ = app.update(Message::ToggleStartInTaskMode);
    assert!(app.start_in_task_mode && app.composer_mode == ComposerMode::Task);
}

#[test]
fn 다른_화면에서_보내는_부탁은_태스크로_나가지_않는다() {
    let sends: [fn(&mut App) -> Message; 5] = [
        |app| {
            app.image_prompt_draft = "고양이".into();
            Message::GenerateImagePrompt
        },
        |app| {
            app.video_prompt_draft = "바다".into();
            Message::GenerateVideoPrompt
        },
        |app| {
            app.import_memory_draft = "커피를 좋아함".into();
            Message::SubmitImportMemory
        },
        |_| Message::StartFeaturePrompt(FEATURE_MODE_CANVAS, "표 만들기".into()),
        |_| Message::StartBotPrompt("bot".into(), "안녕".into()),
    ];
    for (i, send) in sends.into_iter().enumerate() {
        let (mut app, _) = App::new(true);
        app.composer_mode = ComposerMode::Task;
        let msg = send(&mut app);
        let _ = app.update(msg);
        assert!(!app.messages.is_empty(), "{i}: 보내지 않았다");
        assert!(app.composer_mode == ComposerMode::Chat, "{i}: 태스크로 보냈다");
    }
}

#[test]
fn v153_디버그모달_비디오포맷_노트북소스_모델표시명_동작() {
    let (mut app, _) = App::new(true);
    let mut m = ChatMessage::model("응답".into(), String::new(), "Gemini 3".into());
    m.model_display_name = "Gemini 3 Pro".into();
    m.memory_saved = true;
    assert_eq!(m.display_model_label(), "Gemini 3 Pro");
    app.messages.push(m);

    let _ = app.update(Message::OpenDebugInfo(0));
    assert_eq!(app.debug_info_msg_idx, Some(0));
    let _ = app.update(Message::CloseDebugInfo);
    assert!(app.debug_info_msg_idx.is_none());

    let _ = app.update(Message::SetVideoFormat("gif".into()));
    assert_eq!(app.video_format, "gif");

    let _ = app.update(Message::NotebookEmojiChanged("📚".into()));
    assert_eq!(app.editing_notebook.emoji, "📚");
    let _ = app.update(Message::NotebookUrlDraftChanged("https://example.com".into()));
    let _ = app.update(Message::AddNotebookUrlSource);
    assert!(app.editing_notebook.sources.contains(&"https://example.com".to_string()));
    assert!(app.notebook_url_draft.is_empty());
}

#[test]
fn 스트림_세대_번호_구_이벤트_차단() {
    let (mut app, _) = App::new(true);
    let _ = app.dispatch_prompt("첫 질문".into(), Vec::new());
    let first_seq = app.stream_seq;
    assert!(app.is_streaming);

    // 새 스트림으로 전환하거나 취소하면 세대 번호가 증가하고 이전 세대 이벤트는 무시된다.
    app.cancel_active_stream();
    assert_ne!(app.stream_seq, first_seq);
    assert!(!app.is_streaming);

    let _ = app.update(Message::StreamReceived(
        first_seq,
        StreamEvent::Chunk(Box::new(dummy_chunk("구 청크", ""))),
    ));
    let _ = app.update(Message::StreamReceived(
        first_seq,
        StreamEvent::Error("구 오류".into()),
    ));
    assert!(app.messages.last().unwrap().raw_text.is_empty());
    assert!(app.error_banner.is_none());

    // 새 스트림 시작 후에도 구 세대 이벤트는 차단되고 현재 세대 이벤트만 반영된다.
    let _ = app.dispatch_prompt("둘째 질문".into(), Vec::new());
    let second_seq = app.stream_seq;
    let _ = app.update(Message::StreamReceived(
        first_seq,
        StreamEvent::Done(Box::new(dummy_chunk("", "오염"))),
    ));
    assert!(app.is_streaming);
    assert!(app.messages.last().unwrap().raw_text.is_empty());

    let _ = app.update(Message::StreamReceived(
        second_seq,
        StreamEvent::Chunk(Box::new(dummy_chunk("정상 응답", ""))),
    ));
    assert_eq!(app.messages.last().unwrap().raw_text, "정상 응답");
}

#[test]
fn 마크다운_dirty_쓰로틀_중_일반_델타_구_ast_미오염() {
    let (mut app, _) = App::new(true);
    app.messages
        .push(ChatMessage::model(String::new(), String::new(), String::new()));

    // 1) 미완성 코드 펜스 파싱 (last_stream_reparse 갱신)
    let ch1 = dummy_chunk("```rust\nlet a = 1;", "");
    app.apply_chunk(&ch1, false);
    assert!(!app.stream_markdown_dirty);
    assert_eq!(
        app.messages.last().unwrap().markdown.code_block_text(0, 0),
        Some("let a = 1;")
    );

    // 2) 80ms 이내 구조 변경 델타(코드 펜스 닫기) -> dirty 전환, 재파싱 지연
    app.last_stream_reparse = Some(std::time::Instant::now());
    let ch2 = dummy_chunk("\n```\n", "");
    app.apply_chunk(&ch2, false);
    assert!(app.stream_markdown_dirty);
    assert_eq!(
        app.messages.last().unwrap().markdown.code_block_text(0, 0),
        Some("let a = 1;")
    );

    // 3) 여전히 80ms 이내 일반 텍스트 델타 -> raw_text에만 누적되고 구 코드블록 AST는 오염되지 않아야 한다.
    app.last_stream_reparse = Some(std::time::Instant::now());
    let ch3 = dummy_chunk("펜스 바깥 문장", "");
    app.apply_chunk(&ch3, false);
    assert!(app.stream_markdown_dirty);
    assert_eq!(
        app.messages.last().unwrap().raw_text,
        "```rust\nlet a = 1;\n```\n펜스 바깥 문장"
    );
    assert_eq!(
        app.messages.last().unwrap().markdown.code_block_text(0, 0),
        Some("let a = 1;")
    );

    // 4) 완료 청크에서 dirty가 해소되며 전체가 정상 재파싱된다.
    let ch4 = dummy_chunk("", "");
    app.apply_chunk(&ch4, true);
    assert!(!app.stream_markdown_dirty);
    assert_eq!(
        app.messages.last().unwrap().markdown.code_block_text(0, 0),
        Some("let a = 1;\n")
    );
}

#[test]
fn 원격_도구_로그_시간순_보존_및_현재_도구_인자_상태_정합성() {
    let (mut app, _) = App::new(true);
    for i in 1..=25 {
        let ev = ToolExecEvent {
            tool_name: format!("tool_{i}"),
            args_brief: format!("arg_{i}"),
            phase: "started".into(),
            ..ToolExecEvent::default()
        };
        let _ = app.update(Message::RemoteEventReceived(RemoteEvent::Tool(ev)));
    }
    assert_eq!(app.remote_status.recent_events.len(), 20);
    assert_eq!(app.remote_status.recent_events.first().unwrap().tool_name, "tool_6");
    assert_eq!(app.remote_status.recent_events.last().unwrap().tool_name, "tool_25");
    assert_eq!(app.remote_status.current_tool, "tool_25");
    assert_eq!(app.remote_status.current_tool_args, "arg_25");

    let done_ev = ToolExecEvent {
        tool_name: "tool_25".into(),
        phase: "turn_completed".into(),
        ..ToolExecEvent::default()
    };
    let _ = app.update(Message::RemoteEventReceived(RemoteEvent::Tool(done_ev)));
    assert!(app.remote_status.current_tool.is_empty());
    assert!(app.remote_status.current_tool_args.is_empty());
    assert_eq!(app.remote_status.recent_events.len(), 20);
    assert_eq!(app.remote_status.recent_events.first().unwrap().tool_name, "tool_7");
    assert_eq!(app.remote_status.recent_events.last().unwrap().phase, "turn_completed");
}

#[test]
fn 첨부_삭제_및_스트림_종료시_임시_미디어만_안전_삭제() {
    let (mut app, _) = App::new(true);
    let media_dir = capture::media_temp_dir();
    std::fs::create_dir_all(&media_dir).expect("임시 미디어 디렉터리 준비");

    let pid = std::process::id();
    let temp_remove = media_dir.join(format!("gemini-screen-uitest-rm-{pid}.png"));
    let temp_done = media_dir.join(format!("gemini-voice-uitest-done-{pid}.wav"));
    let user_keep = std::env::temp_dir().join(format!("gemini-user-keep-{pid}.png"));

    std::fs::write(&temp_remove, b"tmp1").unwrap();
    std::fs::write(&temp_done, b"tmp2").unwrap();
    std::fs::write(&user_keep, b"user").unwrap();

    // 1) RemoveAttachment: 관리 대상 임시 파일만 삭제, 일반 사용자 파일은 유지
    app.attached_files = vec![temp_remove.clone(), user_keep.clone()];
    let _ = app.update(Message::RemoveAttachment(0));
    assert!(!temp_remove.exists());
    let _ = app.update(Message::RemoveAttachment(0));
    assert!(user_keep.exists());

    // 2) 스트림 전송 후 Done 수신 시 관리 대상 임시 파일만 삭제, 일반 사용자 파일은 유지
    let _ = app.dispatch_prompt("확인".into(), vec![temp_done.clone(), user_keep.clone()]);
    assert!(temp_done.exists());
    let seq = app.stream_seq;
    let _ = app.update(Message::StreamReceived(
        seq,
        StreamEvent::Done(Box::new(dummy_chunk("", "완료"))),
    ));
    assert!(!temp_done.exists());
    assert!(user_keep.exists());

    let _ = std::fs::remove_file(&user_keep);
}

#[test]
fn 사이드바_폭_클램프와_동적_말줄임_계산() {
    assert_eq!(clamp_sidebar_width(120.0, 1240.0), SIDEBAR_MIN_WIDTH);
    assert_eq!(clamp_sidebar_width(600.0, 1240.0), SIDEBAR_MAX_WIDTH);
    assert_eq!(clamp_sidebar_width(340.4, 1240.0), 340.0);
    // 좁은 창(660px)에서는 본문 최소폭(360px)을 보장하기 위해 300px까지만 허용된다.
    assert_eq!(clamp_sidebar_width(420.0, 660.0), 300.0);

    assert_eq!(sidebar_text_units(SIDEBAR_DEFAULT_WIDTH, 28), 28);
    assert!(sidebar_text_units(420.0, 28) > 40);
    assert!(sidebar_text_units(SIDEBAR_MIN_WIDTH, 28) < 28);
}

#[test]
fn 경량_sse_빈_full_text_증분_누적() {
    let mut msg = ChatMessage::model(String::new(), String::new(), String::new());
    assert!(!msg.push_delta("안녕", "", true));
    assert!(!msg.push_delta("하세요", "", true));
    assert_eq!(msg.raw_text, "안녕하세요");
    // 전체 교체 패킷이 오면 덮어쓴다
    assert!(!msg.push_delta("", "최종 문장", false));
    assert_eq!(msg.raw_text, "최종 문장");
}

#[test]
fn allows_only_http_and_https_schemes() {
    assert!(is_safe_external_url("https://gemini.google.com/app"));
    assert!(is_safe_external_url("http://localhost:8080/test"));
    assert!(!is_safe_external_url("file:///etc/passwd"));
    assert!(!is_safe_external_url("javascript:alert(1)"));
    assert!(!is_safe_external_url("ssh://user@host"));
    assert!(!is_safe_external_url("https://example.com\nmalicious"));
    assert!(!is_safe_external_url(""));
}

#[test]
fn 타임존_오프셋과_그레고리력_타임스탬프_포맷() {
    assert_eq!(parse_tz_offset_hhmm("+0900"), Some(32_400));
    assert_eq!(parse_tz_offset_hhmm("-0530"), Some(-19_800));
    assert_eq!(parse_tz_offset_hhmm("invalid"), None);
    // 5바이트 비ASCII 입력에서 UTF-8 슬라이싱 패닉이 발생하지 않아야 한다.
    assert_eq!(parse_tz_offset_hhmm("+가0"), None);
    assert_eq!(civil_from_days(0), (1970, 1, 1));
    assert_eq!(civil_from_days(20_555), (2026, 4, 12));

    // 2024-03-15 05:30:00 UTC == KST(+0900) 2024-03-15 14:30 (오후 2:30)
    let ts = 1_710_480_600i64;
    let ko = format_turn_timestamp(ts, 32_400, Locale::Ko);
    let en = format_turn_timestamp(ts, 32_400, Locale::En);
    let ja = format_turn_timestamp(ts, 32_400, Locale::Ja);
    let zh = format_turn_timestamp(ts, 32_400, Locale::Zh);
    assert!(ko.contains("2024년 3월 15일") && ko.contains("오후 2:30"), "ko={ko}");
    assert!(en.contains("Mar 15, 2024") && en.contains("2:30 PM"), "en={en}");
    assert!(ja.contains("2024年3月15日") && ja.contains("午後 2:30"), "ja={ja}");
    assert!(zh.contains("2024年3月15日") && zh.contains("下午 2:30"), "zh={zh}");
}

#[test]
fn 데몬_지연_기동_복구_및_중복_재조회_방지() {
    use super::RemoteStatusSnapshot;

    // 1) RemoteEvent::Status로 미연결 -> 연결 복구 시 초기 데이터 재조회 트리거
    let (mut app, _) = App::new(true);
    let _ = app.update(Message::HealthLoaded(Err("socket missing".into())));
    assert!(!app.daemon_connected);
    assert!(app.error_banner.is_some());
    let seq_before = app.conv_list_seq;

    let snap = RemoteStatusSnapshot {
        device_name: "workstation-1".into(),
        remote_enabled: true,
        ..RemoteStatusSnapshot::default()
    };
    let _ = app.update(Message::RemoteEventReceived(RemoteEvent::Status(snap)));
    assert!(app.daemon_connected);
    assert_eq!(app.daemon_label, "workstation-1");
    assert!(app.error_banner.is_none());
    assert_ne!(app.conv_list_seq, seq_before);

    // 이미 연결된 상태에서 후속 Status 이벤트는 불필요한 재조회를 트리거하지 않는다.
    let seq_connected = app.conv_list_seq;
    let _ = app.update(Message::RemoteEventReceived(RemoteEvent::Status(
        RemoteStatusSnapshot::default(),
    )));
    assert_eq!(app.conv_list_seq, seq_connected);

    // 2) RemoteStatusLoaded(Ok)로도 동일하게 복구된다.
    let _ = app.update(Message::HealthLoaded(Err("daemon restarted".into())));
    assert!(!app.daemon_connected);
    let seq_down = app.conv_list_seq;
    let _ = app.update(Message::RemoteStatusLoaded(Ok(RemoteStatusSnapshot {
        device_name: "workstation-2".into(),
        ..RemoteStatusSnapshot::default()
    })));
    assert!(app.daemon_connected);
    assert_eq!(app.daemon_label, "workstation-2");
    assert!(app.error_banner.is_none());
    assert_ne!(app.conv_list_seq, seq_down);
}

