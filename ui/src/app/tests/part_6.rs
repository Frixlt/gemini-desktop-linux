#![allow(unused_imports)]
use super::*;

#[test]
fn 대화_갱신_시_도구활동_및_사고과정_접기펴기_상태_유지() {
    use crate::ipc::{ConversationTurn, ListTurnsResponse, RemoteToolActivity};

    let make_turn = |req_id: &str, resp_id: &str, tool_count: usize| ConversationTurn {
        request_id: req_id.into(),
        response_id: resp_id.into(),
        user_text: format!("질문 {req_id}"),
        model_text: String::new(),
        thoughts: "생각 중".into(),
        tool_activities: (0..tool_count)
            .map(|i| RemoteToolActivity {
                id: format!("t_{i}"),
                name: format!("tool_{i}"),
                ..Default::default()
            })
            .collect(),
        timestamp_unix: 100,
        ..Default::default()
    };

    let (mut app, _) = App::new(true);
    app.active_conv_id = Some("c_tools".into());
    app.conv_load_seq = 1;

    // 1) 초기 로드: 3개 모델 턴 (req+resp 있음, req만 있음, ID 없음)
    let _ = app.update(Message::TurnsLoaded(
        1,
        "c_tools".into(),
        Ok(ListTurnsResponse {
            turns: vec![
                make_turn("r_1", "rc_1", 2),
                make_turn("r_2", "rc_2_old", 3),
                make_turn("", "", 1),
            ],
        }),
    ));
    // 사용자/모델 번갈아 6개 메시지: 모델 인덱스는 1, 3, 5
    assert_eq!(app.messages.len(), 6);
    assert_eq!(app.messages[1].tools_expanded, None);
    assert!(!app.messages[1].thoughts_expanded);

    // 2) 사용자가 1번 모델은 도구 펼침 + 사고 과정 펼침, 2번 모델은 도구 펼침, 3번 모델은 도구 펼침
    let _ = app.update(Message::ToggleMessageTools(1));
    let _ = app.update(Message::ToggleMessageThoughts(1));
    let _ = app.update(Message::ToggleMessageTools(3));
    let _ = app.update(Message::ToggleMessageTools(5));
    assert_eq!(app.messages[1].tools_expanded, Some(true));
    assert!(app.messages[1].thoughts_expanded);
    assert_eq!(app.messages[3].tools_expanded, Some(true));
    assert_eq!(app.messages[5].tools_expanded, Some(true));

    // 3) 대화 갱신(TurnsLoaded): 도구 개수가 늘고 2번 턴 response_id 변경, 3번 턴에 ID가 새로 부여됨
    let _ = app.update(Message::TurnsLoaded(
        1,
        "c_tools".into(),
        Ok(ListTurnsResponse {
            turns: vec![
                make_turn("r_1", "rc_1", 5),
                make_turn("r_2", "rc_2_new", 10),
                make_turn("r_3", "rc_3", 53),
            ],
        }),
    ));
    assert_eq!(app.messages[1].tools_expanded, Some(true));
    assert!(app.messages[1].thoughts_expanded);
    assert_eq!(app.messages[3].tools_expanded, Some(true));
    assert_eq!(app.messages[5].tools_expanded, Some(true));

    // 4) 사용자가 5번 모델 도구 활동을 다시 접음(Some(false)) -> 재갱신 시 접힘 상태도 유지
    let _ = app.update(Message::ToggleMessageTools(5));
    assert_eq!(app.messages[5].tools_expanded, Some(false));
    let _ = app.update(Message::TurnsLoaded(
        1,
        "c_tools".into(),
        Ok(ListTurnsResponse {
            turns: vec![
                make_turn("r_1", "rc_1", 5),
                make_turn("r_2", "rc_2_new", 10),
                make_turn("r_3", "rc_3", 54),
            ],
        }),
    ));
    assert_eq!(app.messages[5].tools_expanded, Some(false));

    // 5) 다른 대화로 전환(SelectConversation) 후 로드 시에는 기본 상태로 초기화
    let _ = app.update(Message::SelectConversation("c_other".into(), "Other".into()));
    let next_seq = app.conv_load_seq;
    let _ = app.update(Message::TurnsLoaded(
        next_seq,
        "c_other".into(),
        Ok(ListTurnsResponse {
            turns: vec![make_turn("r_other", "rc_other", 2)],
        }),
    ));
    assert_eq!(app.messages[1].tools_expanded, None);
    assert!(!app.messages[1].thoughts_expanded);
}

#[test]
fn 스트리밍_도구_실행_중에도_사용자_접기_펴기_토글_반영() {
    let (mut app, _) = App::new(true);
    app.is_streaming = true;
    app.remote_status.current_tool = "run_command".into();
    app.messages.push(ChatMessage::user("hi".into(), vec![]));
    app.messages.push(ChatMessage::model(String::new(), String::new(), "gemini".into()));

    // 기본값 None: live_tool_running 중이므로 화면엔 펼쳐진 상태 -> 토글하면 Some(false)로 접혀야 한다
    assert_eq!(app.messages[1].tools_expanded, None);
    let _ = app.update(Message::ToggleMessageTools(1));
    assert_eq!(app.messages[1].tools_expanded, Some(false));

    // 다시 토글하면 Some(true)로 펼쳐짐
    let _ = app.update(Message::ToggleMessageTools(1));
    assert_eq!(app.messages[1].tools_expanded, Some(true));
}

#[test]
fn 새로고침_배너_모달_사이드바_토글시_채팅_스크롤_상태_및_뷰_일관성() {
    let (mut app, _) = App::new(true);
    let win_id = iced::window::Id::unique();
    app.main_window = Some(win_id);
    app.active_conv_id = Some("c_scroll".into());
    app.messages.push(ChatMessage::user("질문".into(), vec![]));
    app.messages.push(ChatMessage::model(
        "충분히 긴 응답 본문".into(),
        String::new(),
        "gemini".into(),
    ));

    // 1) 상단 진행선·배너·팝오버·모달·사이드바 토글 전후 view()가 고정 슬롯 구조로 정상 빌드됨
    let _ = app.view(win_id);
    app.refreshing_conversation = true;
    let _ = app.view(win_id);
    app.refreshing_conversation = false;
    app.file_hovering = true;
    app.error_banner = Some("일시 오류".into());
    app.temporary_chat = true;
    let _ = app.view(win_id);
    app.file_hovering = false;
    app.error_banner = None;
    app.temporary_chat = false;
    app.chat_scrolled_up = true;
    app.model_menu_open = true;
    let _ = app.view(win_id);
    app.model_menu_open = false;
    app.search_modal_open = true;
    let _ = app.view(win_id);
    app.search_modal_open = false;
    app.sidebar_open = false;
    let _ = app.view(win_id);
    app.sidebar_open = true;
    let _ = app.view(win_id);

    // 2) 새 프롬프트 전송 시 이전 스크롤·새로고침 잔여 플래그가 초기화되어야 한다
    app.chat_scrolled_up = true;
    app.refreshing_conversation = true;
    app.preserve_scroll_on_turns_load = true;
    let _ = app.dispatch_prompt("새 질문".into(), vec![]);
    assert!(!app.chat_scrolled_up);
    assert!(!app.refreshing_conversation);
    assert!(!app.preserve_scroll_on_turns_load);

    // 3) 스트림 완료 시 chat_scrolled_up이 false로 정리되어 후속 SSE 새로고침에서도 맨 아래 유지
    app.chat_scrolled_up = true;
    let seq = app.stream_seq;
    let done_chunk: ChatStreamChunk = serde_json::from_str(
        r#"{"type":"done","conversation_id":"c_scroll","text":"응답 완료","done":true}"#,
    )
    .unwrap();
    let _ = app.update(Message::StreamReceived(
        seq,
        StreamEvent::Done(Box::new(done_chunk)),
    ));
    assert!(!app.is_streaming);
    assert!(!app.chat_scrolled_up);
}

#[test]
fn 긴_에러_배너_정규화_및_대화목록_재조회_성공시_배너_해제() {
    use super::ListConversationsResponse;
    use std::borrow::Cow;

    let short = "대화 목록 조회 실패: 일시적 오류";
    assert!(matches!(
        crate::chat_view::format_error_banner_text(short),
        Cow::Borrowed(s) if s == short
    ));

    let long_raw = format!("line1\n\tline2 {}", "x".repeat(300));
    let formatted = crate::chat_view::format_error_banner_text(&long_raw);
    assert!(!formatted.contains('\n'));
    assert!(formatted.ends_with('…'));
    assert!(formatted.chars().count() <= 241);

    let (mut app, _) = App::new(true);
    let _ = app.update(Message::ConversationsLoaded(Err("일시적 타임아웃".into())));
    assert!(app.error_banner.is_some());

    let _ = app.update(Message::ConversationsLoaded(Ok(ListConversationsResponse {
        conversations: vec![],
        next_page_token: String::new(),
    })));
    assert!(app.error_banner.is_none());

    // 다른 종류의 에러 배너는 대화 목록 성공으로 덮어 지우지 않는다.
    app.error_banner = Some("스트리밍 오류: 연결 끊김".into());
    let _ = app.update(Message::ConversationsLoaded(Ok(ListConversationsResponse {
        conversations: vec![],
        next_page_token: String::new(),
    })));
    assert_eq!(app.error_banner.as_deref(), Some("스트리밍 오류: 연결 끊김"));
}
