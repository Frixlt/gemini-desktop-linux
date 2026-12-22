#![allow(unused_imports)]
use super::*;

#[test]
fn refresh_shortcut_and_auto_refresh_guards() {
    use iced::keyboard;
    use std::time::{Duration, Instant};

    assert!(super::is_refresh_shortcut(
        &keyboard::Key::Character("r".into()),
        keyboard::Modifiers::CTRL,
    ));
    assert!(super::is_refresh_shortcut(
        &keyboard::Key::Character("R".into()),
        keyboard::Modifiers::CTRL,
    ));
    assert!(super::is_refresh_shortcut(
        &keyboard::Key::Named(keyboard::key::Named::F5),
        keyboard::Modifiers::empty(),
    ));
    assert!(!super::is_refresh_shortcut(
        &keyboard::Key::Character("r".into()),
        keyboard::Modifiers::empty(),
    ));

    let now = Instant::now();
    let cooldown = Duration::from_millis(800);
    // 일치 세션 + 비스트리밍 + 유휴 -> 자동 갱신 허용
    assert!(super::should_auto_refresh_conversation(
        Some("c_1"),
        "c_1",
        true,
        false,
        false,
        None,
        now,
        cooldown,
    ));
    // 다른 대화방 -> 차단
    assert!(!super::should_auto_refresh_conversation(
        Some("c_1"),
        "c_2",
        true,
        false,
        false,
        None,
        now,
        cooldown,
    ));
    // 빈 session_id -> 차단
    assert!(!super::should_auto_refresh_conversation(
        Some("c_1"),
        "",
        true,
        false,
        false,
        None,
        now,
        cooldown,
    ));
    // 스트리밍 중 -> 차단
    assert!(!super::should_auto_refresh_conversation(
        Some("c_1"),
        "c_1",
        true,
        true,
        false,
        None,
        now,
        cooldown,
    ));
    // 이미 새로고침 진행 중(in-flight) -> 차단
    assert!(!super::should_auto_refresh_conversation(
        Some("c_1"),
        "c_1",
        true,
        false,
        true,
        None,
        now,
        cooldown,
    ));
    // 쿨다운 이내 연속 이벤트 -> 차단
    assert!(!super::should_auto_refresh_conversation(
        Some("c_1"),
        "c_1",
        true,
        false,
        false,
        Some(now - Duration::from_millis(200)),
        now,
        cooldown,
    ));
    // 쿨다운 경과 후 -> 허용
    assert!(super::should_auto_refresh_conversation(
        Some("c_1"),
        "c_1",
        true,
        false,
        false,
        Some(now - Duration::from_secs(2)),
        now,
        cooldown,
    ));
}

#[test]
fn manual_and_sse_refresh_state_transitions_respect_streaming_guard() {
    let (mut app, _) = App::new(true);
    app.active_conv_id = Some("c_live".into());
    app.is_streaming = true;

    // 스트리밍 중에는 수동 새로고침이 무시되어야 한다.
    let _ = app.update(Message::RefreshActiveConversation);
    assert!(!app.refreshing_conversation);

    // 스트리밍 중에는 SSE conversations_updated / turn_completed도 무시되어야 한다.
    let _ = app.update(Message::RemoteEventReceived(RemoteEvent::Tool(
        ToolExecEvent {
            session_id: "c_live".into(),
            tool_name: "conversations_updated".into(),
            phase: "status_changed".into(),
            ..ToolExecEvent::default()
        },
    )));
    assert!(!app.refreshing_conversation);

    // 스트리밍 종료 후 일치하는 turn_completed 수신 시 자동 새로고침 시작
    app.is_streaming = false;
    let _ = app.update(Message::RemoteEventReceived(RemoteEvent::Tool(
        ToolExecEvent {
            session_id: "c_live".into(),
            tool_name: "remote_session".into(),
            phase: "turn_completed".into(),
            ..ToolExecEvent::default()
        },
    )));
    assert!(app.refreshing_conversation);
    assert!(app.preserve_scroll_on_turns_load);

    // Verify i18n lookup keys (English default + Russian)
    assert_eq!(
        crate::i18n::t(Locale::En, "Blocked by server policy · Not received on PC"),
        "Blocked by server policy · Not received on PC"
    );
    assert_eq!(
        crate::i18n::t(Locale::En, "Refresh conversation (Ctrl+R)"),
        "Refresh conversation (Ctrl+R)"
    );
}

#[test]
fn sidebar_in_progress_transitions_and_pulse_timer_guard() {
    let (mut app, _) = App::new(true);
    app.conversations = vec![
        crate::ipc::ConversationSummary {
            conversation_id: "c_dummy_1".into(),
            title: "Sample chat 1".into(),
            has_unread: true,
            ..Default::default()
        },
        crate::ipc::ConversationSummary {
            conversation_id: "c_dummy_2".into(),
            title: "Sample chat 2".into(),
            ..Default::default()
        },
    ];

    // 1) 초기 유휴 상태: 진행 중 대화 0건 -> 펄스 타이머 비활성 조건
    assert!(!app.has_any_in_progress_conversation());
    assert!(!app.is_conv_summary_in_progress(&app.conversations[0]));
    assert!(!app.is_conv_summary_in_progress(&app.conversations[1]));

    // 2) 유휴 세션(active_sessions에만 있고 running_sessions에는 없음)은 오탐 금지
    let _ = app.update(Message::RemoteEventReceived(RemoteEvent::Status(
        crate::ipc::RemoteStatusSnapshot {
            active_sessions: vec!["c_dummy_1".into()],
            running_sessions: vec![],
            ..Default::default()
        },
    )));
    assert!(!app.has_any_in_progress_conversation());
    assert!(!app.is_conv_summary_in_progress(&app.conversations[0]));

    // 3) 원격 도구 started 이벤트 수신 시 진행 중으로 전이 + 펄스 타이머 활성 조건 충족
    let _ = app.update(Message::RemoteEventReceived(RemoteEvent::Tool(
        ToolExecEvent {
            session_id: "c_dummy_1".into(),
            tool_name: "view_file".into(),
            phase: "started".into(),
            ..ToolExecEvent::default()
        },
    )));
    assert!(app.has_any_in_progress_conversation());
    assert!(app.is_conv_summary_in_progress(&app.conversations[0]));
    assert!(!app.is_conv_summary_in_progress(&app.conversations[1]));

    // ConvFilter::InProgress에 원격 실행 중인 대화방도 포함되어야 함
    app.conv_filter = crate::ConvFilter::InProgress;
    let filtered = app.filtered_conversations();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].conversation_id, "c_dummy_1");

    // 4) PulseTick이 4단계(0->1->2->3->0)로 순환
    assert_eq!(app.in_progress_pulse_phase, 0);
    let _ = app.update(Message::PulseTick);
    assert_eq!(app.in_progress_pulse_phase, 1);
    let _ = app.update(Message::PulseTick);
    assert_eq!(app.in_progress_pulse_phase, 2);
    let _ = app.update(Message::PulseTick);
    assert_eq!(app.in_progress_pulse_phase, 3);
    let _ = app.update(Message::PulseTick);
    assert_eq!(app.in_progress_pulse_phase, 0);

    // 5) 단일 도구 finished만으로는 턴이 아직 끝나지 않았으므로 진행 중 유지
    let _ = app.update(Message::RemoteEventReceived(RemoteEvent::Tool(
        ToolExecEvent {
            session_id: "c_dummy_1".into(),
            tool_name: "view_file".into(),
            phase: "finished".into(),
            ..ToolExecEvent::default()
        },
    )));
    assert!(app.is_conv_summary_in_progress(&app.conversations[0]));

    // 6) turn_completed 수신 시 즉시 해제 + 펄스 타이머 비활성 조건 복귀
    let _ = app.update(Message::RemoteEventReceived(RemoteEvent::Tool(
        ToolExecEvent {
            session_id: "c_dummy_1".into(),
            tool_name: "remote_session".into(),
            phase: "turn_completed".into(),
            ..ToolExecEvent::default()
        },
    )));
    assert!(!app.is_conv_summary_in_progress(&app.conversations[0]));
    assert!(!app.has_any_in_progress_conversation());

    // 7) 로컬 UI 스트리밍 중인 대화방도 진행 중으로 표시
    app.active_conv_id = Some("c_dummy_2".into());
    app.is_streaming = true;
    assert!(app.has_any_in_progress_conversation());
    assert!(app.is_conv_summary_in_progress(&app.conversations[1]));
    app.is_streaming = false;
    assert!(!app.has_any_in_progress_conversation());
}

