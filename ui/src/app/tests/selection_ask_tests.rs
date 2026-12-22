use super::*;
use iced::{Point, Size};

#[test]
fn chat_scroll_clears_selection_ask_pill_when_offset_moves() {
    let (mut app, _) = App::new(true);
    app.chat_scroll_abs_y = 100.0;
    app.text_selection_ask = Some(crate::selectable_text::SelectionSnapshot {
        text: "выделенный фрагмент".into(),
        anchor: Point::new(220.0, 140.0),
        viewport_size: Some(Size::new(800.0, 600.0)),
    });

    // Small jitter (<= 4px) keeps the floating pill visible.
    let _ = app.update(Message::ChatScrolled(ChatViewport {
        rel_y: 0.5,
        abs_y: 102.0,
        gap: 200.0,
        overflow: true,
    }));
    assert!(app.text_selection_ask.is_some());

    // Actual scroll (> 4px) dismisses the floating pill so it never floats detached.
    let _ = app.update(Message::ChatScrolled(ChatViewport {
        rel_y: 0.6,
        abs_y: 130.0,
        gap: 170.0,
        overflow: true,
    }));
    assert!(app.text_selection_ask.is_none());
}

#[test]
fn has_any_overlay_open_tracks_modals_and_popovers() {
    let (mut app, _) = App::new(true);
    assert!(!app.has_any_overlay_open());

    app.settings_modal_open = true;
    assert!(app.has_any_overlay_open());
    app.settings_modal_open = false;

    app.header_conv_menu_open = true;
    assert!(app.has_any_overlay_open());
    app.header_conv_menu_open = false;

    app.search_modal_open = true;
    assert!(app.has_any_overlay_open());
    app.search_modal_open = false;
    assert!(!app.has_any_overlay_open());
}

#[test]
fn ask_gemini_from_selection_populates_reply_quote_and_clears_pill() {
    let (mut app, _) = App::new(true);
    app.text_selection_ask = Some(crate::selectable_text::SelectionSnapshot {
        text: "  Два студента наугад решают тест  ".into(),
        anchor: Point::new(300.0, 180.0),
        viewport_size: Some(Size::new(900.0, 650.0)),
    });
    let _ = app.update(Message::AskGeminiWithSelection);
    assert!(app.text_selection_ask.is_none());
    assert_eq!(
        app.reply_quote.as_deref(),
        Some("Два студента наугад решают тест")
    );
}

#[test]
fn viewed_image_tool_card_expand_and_open_preview_loads_local_image() {
    let tmp = std::env::temp_dir().join("gemini_ui_viewed_img_test.png");
    let _ = std::fs::write(&tmp, b"fake-png-bytes");
    let path_str = tmp.to_string_lossy().to_string();
    let cache_key = crate::markdown_view::local_image_cache_key(&tmp);

    let (mut app, _) = App::new(true);
    let mut msg = ChatMessage::model(String::new(), String::new(), String::new());
    msg.tool_activities.push(crate::ipc::RemoteToolActivity {
        action: "Viewed image".into(),
        detail: path_str.clone(),
        viewed_images: vec![path_str.clone()],
        ..Default::default()
    });
    app.messages.push(msg);

    // Expanding the tool card queues on-demand loading for the viewed image.
    let _ = app.update(Message::ToggleToolCard("0:0".into()));
    assert!(app.expanded_tool_cards.contains("0:0"));
    assert!(app.inflight_image_keys.contains(&cache_key));

    // Clicking the viewed image row opens the lightbox and also triggers on-demand load if uncached.
    app.inflight_image_keys.clear();
    let open_url = format!("file://{path_str}");
    let _ = app.update(Message::OpenImagePreview {
        cache_key: cache_key.clone(),
        title: "gemini_ui_viewed_img_test.png".into(),
        source_url: open_url,
    });
    assert!(app.image_preview.is_some());
    assert!(app.inflight_image_keys.contains(&cache_key));

    let _ = std::fs::remove_file(&tmp);
}

#[test]
fn goal_item_toggle_requires_edit_mode() {
    let (mut app, _) = App::new(true);
    app.active_conv_id = Some("conv-goals-lock".into());
    {
        let st = app.goals.ensure_mut("conv-goals-lock");
        st.items.push(crate::ipc_inspector::GoalItem {
            id: "t1".into(),
            text: "Step 1".into(),
            status: "pending".into(),
            source: "user".into(),
        });
    }
    // Read-only mode: clicking/toggling must be ignored.
    app.goals.editor_open = false;
    let _ = app.update(Message::ToggleGoalItemStatus("t1".into()));
    assert_eq!(app.goals.by_conv["conv-goals-lock"].items[0].status, "pending");

    // Edit mode (pencil pressed): toggling advances status.
    app.goals.editor_open = true;
    let _ = app.update(Message::ToggleGoalItemStatus("t1".into()));
    assert_eq!(app.goals.by_conv["conv-goals-lock"].items[0].status, "in_progress");
}

#[test]
fn live_work_duration_ticks_while_streaming_and_during_bg_tasks() {
    let (mut app, _) = App::new(true);
    app.active_conv_id = Some("conv-stopwatch".into());
    let mut msg = ChatMessage::model(String::new(), String::new(), String::new());
    msg.duration_ms = 5_000;

    // Idle finished message stays at base duration.
    assert_eq!(app.live_work_duration_ms(&msg, true), (5_000, false));

    // Active foreground stream adds live elapsed time on top of accumulated base duration.
    app.is_streaming = true;
    app.stream_started_at = Some(std::time::Instant::now() - std::time::Duration::from_secs(3));
    let (dur_stream, live_stream) = app.live_work_duration_ms(&msg, true);
    assert!(live_stream);
    assert!(dur_stream >= 7_900, "expected >= 7900ms, got {dur_stream}");

    // Non-last model messages never tick live.
    assert_eq!(app.live_work_duration_ms(&msg, false), (5_000, false));

    // After StreamEvent::Done while a background task is still running, stopwatch keeps ticking.
    app.is_streaming = false;
    app.stream_started_at = None;
    app.last_stream_ended_at = Some((
        "conv-stopwatch".into(),
        std::time::Instant::now() - std::time::Duration::from_secs(2),
    ));
    app.inspector.tasks_by_conv.insert(
        "conv-stopwatch".into(),
        vec![crate::ipc_inspector::TaskInfo {
            id: "task-1".into(),
            status: "running".into(),
            ..Default::default()
        }],
    );
    let (dur_bg, live_bg) = app.live_work_duration_ms(&msg, true);
    assert!(live_bg);
    assert!(dur_bg >= 6_900, "expected >= 6900ms, got {dur_bg}");
}

#[test]
fn opening_inspector_task_preserves_bottom_scroll_state() {
    let (mut app, _) = App::new(true);
    app.active_conv_id = Some("conv-insp-scroll".into());
    app.chat_scrolled_up = false;

    let _ = app.update(Message::OpenInspectorTask("task-42".into()));
    assert!(app.inspector.open);
    assert!(!app.chat_scrolled_up);

    let _ = app.update(Message::CloseInspectorPanel);
    assert!(!app.inspector.open);
    assert!(!app.chat_scrolled_up);
}

#[test]
fn native_quote_sends_and_loads_without_markdown_blockquote_prefix() {
    let (mut app, _) = App::new(true);
    app.reply_quote = Some("Линейное преобразование дисперсии".into());
    app.composer = iced::widget::text_editor::Content::with_text("дай пример");
    app.composer_has_text = true;

    let _ = app.update(Message::SendPrompt);
    assert!(app.reply_quote.is_none());
    let user_msg = app
        .messages
        .iter()
        .find(|m| matches!(m.role, Role::User))
        .expect("user message should be created");
    assert_eq!(user_msg.raw_text, "дай пример");
    assert_eq!(user_msg.quoted_text, "Линейное преобразование дисперсии");
    assert!(!user_msg.raw_text.starts_with("> "));

    // Also verify ConversationTurn with quoted_text populates ChatMessage.quoted_text on load.
    let seq = app.conv_load_seq;
    let turn = ipc::ConversationTurn {
        conversation_id: "c_q".into(),
        request_id: "r_q".into(),
        response_id: "rc_q".into(),
        user_text: "дай пример".into(),
        quoted_text: "Линейное преобразование дисперсии".into(),
        model_text: "Вот пример.".into(),
        ..Default::default()
    };
    let _ = app.update(Message::TurnsLoaded(
        seq,
        "c_q".into(),
        Ok(ipc::ListTurnsResponse { turns: vec![turn] }),
    ));
    assert_eq!(app.messages[0].raw_text, "дай пример");
    assert_eq!(app.messages[0].quoted_text, "Линейное преобразование дисперсии");
}
