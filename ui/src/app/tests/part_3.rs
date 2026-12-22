#![allow(unused_imports)]
use super::*;

#[test]
fn 검색_및_설정_모달_열기시_canvas_preview_닫힘() {
    use super::{CanvasPreviewState, TurnArtifact};

    let make_preview = || CanvasPreviewState {
        msg_idx: 0,
        art_idx: 0,
        artifact: TurnArtifact {
            id: "art1".into(),
            title: "코드".into(),
            language: "rust".into(),
            content: "fn main() {}".into(),
            url: String::new(),
        },
        parsed_markdown: None,
        show_raw: false,
    };

    let (mut app, _) = App::new(true);
    app.canvas_preview = Some(make_preview());
    let _ = app.update(Message::OpenSearchModal);
    assert!(app.search_modal_open);
    assert!(app.canvas_preview.is_none());

    app.canvas_preview = Some(make_preview());
    let _ = app.update(Message::OpenSettingsModal);
    assert!(app.settings_modal_open);
    assert!(!app.search_modal_open);
    assert!(app.canvas_preview.is_none());
}

#[test]
fn 대화_분기_스킬_토글_및_실시간_쿼터_상태_전이() {
    use super::{
        ConversationSummary, GeminiQuotaResult, ListSkillsResponse, RemoteSkill,
    };

    let (mut app, _) = App::new(true);

    // 1) 서버 스킬 로드 → 낙관적 토글 → 실패 시 원복 확인
    let _ = app.update(Message::SkillsLoaded(Ok(ListSkillsResponse {
        skills: vec![RemoteSkill {
            skill_id: "sk-1".into(),
            display_name: "테스트 스킬".into(),
            description: "설명".into(),
            enabled: true,
            is_draft: false,
            is_shared: false,
            updated_at_unix: 0,
        }],
        next_page_token: String::new(),
    })));
    assert!(app.skills_loaded);
    assert!(app.skills[0].enabled);

    let _ = app.update(Message::ToggleSkillEnabled(0));
    assert!(!app.skills[0].enabled);
    assert_eq!(app.toggling_skill_id.as_deref(), Some("sk-1"));

    let _ = app.update(Message::SkillToggled(
        "sk-1".into(),
        true,
        Err("network error".into()),
    ));
    assert!(app.skills[0].enabled, "실패 시 이전 상태로 롤백되어야 함");
    assert!(app.toggling_skill_id.is_none());

    // 2) 실시간 쿼터 반영 확인
    let _ = app.update(Message::QuotaLoaded(Ok(GeminiQuotaResult {
        quotas: vec![],
        best_bard_mode_for_next_turn: "gemini_4_neon".into(),
    })));
    assert_eq!(
        app.quota_info
            .as_ref()
            .map(|q| q.best_bard_mode_for_next_turn.as_str()),
        Some("gemini_4_neon")
    );

    // 3) 대화 분기 성공 시 목록 최상단 삽입 및 활성 대화 전환
    app.conversations.push(ConversationSummary {
        conversation_id: "c_old".into(),
        title: "기존 대화".into(),
        ..ConversationSummary::default()
    });
    app.branching_msg_idx = Some(1);
    let _ = app.update(Message::ConversationBranched(Ok(ConversationSummary {
        conversation_id: "c_branched".into(),
        title: "분기 대화".into(),
        ..ConversationSummary::default()
    })));
    assert!(app.branching_msg_idx.is_none());
    assert_eq!(app.conversations[0].conversation_id, "c_branched");
    assert_eq!(app.active_conv_id.as_deref(), Some("c_branched"));
}

#[test]
fn 스트림이_멈추면_밀린_마크다운을_뒤늦게라도_그린다() {
    let (mut app, _) = App::new(true);
    let _ = app.dispatch_prompt("질문".into(), vec![]);
    assert!(app.is_streaming);
    let seq = app.stream_seq;
    let chunk = |delta: &str| {
        Message::StreamReceived(seq, StreamEvent::Chunk(Box::new(dummy_chunk(delta, ""))))
    };

    let _ = app.update(chunk("```rust\nlet a = 1;"));
    assert!(!app.stream_markdown_dirty);

    // 직전 재파싱 직후(80ms 이내)에 구조가 바뀌는 델타가 오면 파싱을 미룬다.
    app.last_stream_reparse = Some(std::time::Instant::now());
    let _ = app.update(chunk("\nlet b = 2;\n```\n"));
    assert!(app.stream_markdown_dirty);
    assert_eq!(
        app.messages.last().unwrap().markdown.code_block_text(0, 0),
        Some("let a = 1;")
    );

    // 그 뒤로 청크가 오지 않아도(도구 실행 대기 등) 타이머가 밀린 내용을 그린다.
    let _ = app.update(Message::StreamReparseDue);
    assert!(!app.stream_markdown_dirty);
    assert_eq!(
        app.messages.last().unwrap().markdown.code_block_text(0, 0),
        Some("let a = 1;\nlet b = 2;\n")
    );

    // 미뤄 둔 것이 없거나 스트리밍이 끝난 뒤에는 아무것도 하지 않는다.
    let before = app.last_stream_reparse;
    let _ = app.update(Message::StreamReparseDue);
    assert_eq!(app.last_stream_reparse, before);
}

#[test]
fn 스트리밍_중_위로_올리면_따라가기를_멈춘다() {
    let (mut app, _) = App::new(true);
    let _ = app.dispatch_prompt("질문".into(), vec![]);
    assert!(app.is_streaming);
    let seq = app.stream_seq;
    let at = |abs_y: f32, max_y: f32| {
        Message::ChatScrolled(ChatViewport {
            rel_y: abs_y / max_y,
            abs_y,
            gap: max_y - abs_y,
            overflow: true,
        })
    };
    // 청크 하나를 받은 뒤 맨 아래로 따라갔는지(스냅 시각이 찍혔는지) 본다.
    let followed = |app: &mut App| {
        app.last_stream_scroll = None;
        let _ = app.update(Message::StreamReceived(
            seq,
            StreamEvent::Chunk(Box::new(dummy_chunk("가", ""))),
        ));
        app.last_stream_scroll.is_some()
    };

    // 1) 맨 아래에 있을 때 답변이 자라면 상대 위치가 0.96 아래로 떨어져도 벗어난 것이 아니다.
    let _ = app.update(at(1000.0, 1000.0));
    let _ = app.update(at(1000.0, 1200.0));
    assert!(!app.chat_scrolled_up);
    assert!(followed(&mut app));

    // 2) 긴 대화에서 휠 한 칸만 올려도(상대 위치는 여전히 0.96 이상) 따라가기를 멈춘다.
    let _ = app.update(at(5000.0, 5000.0));
    let _ = app.update(at(4940.0, 5000.0));
    assert!(app.chat_scrolled_up);
    assert!(!followed(&mut app));

    // 3) 그동안 답변이 더 자라도 읽던 자리에 그대로 둔다.
    let _ = app.update(at(4940.0, 5300.0));
    assert!(app.chat_scrolled_up);
    assert!(!followed(&mut app));

    // 4) 맨 아래로 돌아오면 다시 따라간다.
    let _ = app.update(at(5300.0, 5300.0));
    assert!(!app.chat_scrolled_up);
    assert!(followed(&mut app));

    // 5) 재파싱으로 내용이 줄어 위치가 당겨진 것은 사용자가 올린 것이 아니다.
    let _ = app.update(at(5200.0, 5200.0));
    assert!(!app.chat_scrolled_up);
    assert!(followed(&mut app));

    // 6) 터치패드로 조금씩 올려도 누적되면 멈춘다.
    for step in 1..=6 {
        let _ = app.update(at(5200.0 - 3.0 * step as f32, 5200.0));
    }
    assert!(app.chat_scrolled_up);

    // 7) ↓ 버튼을 누르면 다시 따라간다.
    let _ = app.update(Message::ScrollChatToBottom);
    assert!(!app.chat_scrolled_up);
    assert!(followed(&mut app));

    // 8) 따라가던 중 스크롤 상태가 초기화돼 맨 위로 한 번에 뛴 것은 사용자가 올린 것이 아니다.
    //    다음 청크가 곧바로 맨 아래로 데려와야 한다(응답 중 화면이 맨 위에 붙는 회귀 방지).
    let _ = app.update(at(5000.0, 5000.0));
    let _ = app.update(at(0.0, 5000.0));
    assert!(!app.chat_scrolled_up);
    assert!(followed(&mut app));

    // 9) 사용자가 여러 걸음으로 끝까지 올린 경우는 맨 위에 그대로 둔다.
    let _ = app.update(at(5000.0, 5000.0));
    let _ = app.update(at(3000.0, 5000.0));
    let _ = app.update(at(0.0, 5000.0));
    assert!(app.chat_scrolled_up);
    assert!(!followed(&mut app));
}

#[test]
fn 채팅_스크롤_플로팅_버튼_및_설정_gems_이동() {
    use super::ActiveSection;

    let (mut app, _) = App::new(true);
    assert!(!app.chat_scrolled_up);

    // 오버플로 있고 위로 올라갔을 때만 플로팅 ↓ 버튼 활성화
    let scrolled = |rel_y: f32, overflow: bool| {
        Message::ChatScrolled(ChatViewport {
            rel_y,
            abs_y: rel_y * 1000.0,
            gap: (1.0 - rel_y) * 1000.0,
            overflow,
        })
    };
    let _ = app.update(scrolled(0.5, false));
    assert!(!app.chat_scrolled_up);
    let _ = app.update(scrolled(0.5, true));
    assert!(app.chat_scrolled_up);
    let _ = app.update(scrolled(0.98, true));
    assert!(!app.chat_scrolled_up);

    // 버튼 클릭 시 즉시 해제
    let _ = app.update(scrolled(0.4, true));
    assert!(app.chat_scrolled_up);
    let _ = app.update(Message::ScrollChatToBottom);
    assert!(!app.chat_scrolled_up);

    // 설정 모달에서 Gems 진입 시 설정 모달 닫히고 GemsHub로 전환
    let _ = app.update(Message::OpenSettingsModal);
    assert!(app.settings_modal_open);
    let _ = app.update(Message::OpenGemsFromSettings);
    assert!(!app.settings_modal_open);
    assert_eq!(app.active_section, ActiveSection::GemsHub);
}

#[test]
fn 공식_일대일_정합화_메뉴_탭_노트북편집_토글() {
    use super::{ActiveSection, Notebook};

    let (mut app, _) = App::new(true);

    // 1) 설정 드롭업 팝오버 토글 및 서브메뉴 배타 전환
    assert!(!app.settings_menu_open);
    let _ = app.update(Message::ToggleSettingsMenu);
    assert!(app.settings_menu_open);
    let _ = app.update(Message::ToggleSettingsThemeSub);
    assert!(app.settings_theme_sub);
    assert!(!app.settings_lang_sub);
    let _ = app.update(Message::ToggleSettingsLangSub);
    assert!(!app.settings_theme_sub);
    assert!(app.settings_lang_sub);

    // 2) 사용량 한도 페이지 전환 시 설정 드롭업 자동 닫힘
    let _ = app.update(Message::SwitchSection(ActiveSection::UsageLimits));
    assert!(!app.settings_menu_open);
    assert_eq!(app.active_section, ActiveSection::UsageLimits);

    // 3) 노트북 기본은 그리드 전용(편집기 닫힘) → 새 노트북/열기 시에만 편집기 열림
    app.notebooks.push(Notebook {
        id: "nb-1".into(),
        title: "테스트 노트북".into(),
        ..Notebook::default()
    });
    let _ = app.update(Message::SwitchSection(ActiveSection::Notebooks));
    assert!(!app.notebook_editor_open);
    let _ = app.update(Message::OpenNotebook("nb-1".into()));
    assert!(app.notebook_editor_open);
    let _ = app.update(Message::CloseNotebookEditor);
    assert!(!app.notebook_editor_open);

    // 4) 맞춤설정 탭/검색 및 동영상 카테고리·템플릿 선택/해제
    let _ = app.update(Message::SetPersonalizeTab("skills".into()));
    assert_eq!(app.personalize_tab, "skills");
    let _ = app.update(Message::PersonalizeSearchChanged("drive".into()));
    assert_eq!(app.personalize_search, "drive");

    let _ = app.update(Message::SetVideoCategory("style".into()));
    assert_eq!(app.video_category, "style");
    let _ = app.update(Message::SelectVideoTemplate(
        "인디 파스텔".into(),
        "프롬프트".into(),
    ));
    assert_eq!(app.video_selected_template.as_deref(), Some("인디 파스텔"));
    assert_eq!(app.video_prompt_draft, "프롬프트");
    let _ = app.update(Message::ClearVideoTemplate);
    assert!(app.video_selected_template.is_none());

    // 5) 이미지 비율/형식 드롭다운 배타 전환 및 선택 시 자동 닫힘
    let _ = app.update(Message::ToggleImageAspectMenu);
    assert!(app.image_aspect_open && !app.image_style_open);
    let _ = app.update(Message::ToggleImageStyleMenu);
    assert!(!app.image_aspect_open && app.image_style_open);
    let _ = app.update(Message::SetImageStyle("파스텔".into()));
    assert!(!app.image_style_open);
    assert_eq!(app.image_style, "파스텔");
}

#[test]
fn remote_tool_activity_deserializes_policy_blocked_and_legacy_json() {
    let legacy: crate::ipc::RemoteToolActivity =
        serde_json::from_str(r#"{"id":"t1","name":"view_file","summary":"a.go"}"#).unwrap();
    assert_eq!(legacy.id, "t1");
    assert!(!legacy.policy_blocked);
    assert!(legacy.namespace.is_empty());
    assert!(legacy.tool_name.is_empty());

    let blocked: crate::ipc::RemoteToolActivity = serde_json::from_str(
        r#"{"id":"t2","name":"파일 쓰기","namespace":"client","tool_name":"write_to_file","policy_blocked":true}"#,
    )
    .unwrap();
    assert_eq!(blocked.namespace, "client");
    assert_eq!(blocked.tool_name, "write_to_file");
    assert!(blocked.policy_blocked);
}

