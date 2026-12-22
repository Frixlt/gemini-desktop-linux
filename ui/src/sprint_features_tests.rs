use crate::ipc::{
    ChatStreamChunk, ConversationSummary, ConversationTurn, ListConversationsResponse,
    ListTurnsResponse, RemoteToolActivity, StreamEvent, ToolConfirmation,
};
use crate::tool_inspector::{
    DiffLineKind, classify_diff_line, extract_edit_target_file, looks_like_diff,
    merge_tool_activity, parse_mcp_display,
};
use crate::{App, ChatMessage, Message};
use iced::Task;

fn make_confirmation(label: &str) -> ToolConfirmation {
    ToolConfirmation {
        title: "Action confirmation".into(),
        description: "Allow action?".into(),
        command: "run".into(),
        approve_text: label.into(),
        deny_text: "Skip".into(),
    }
}

fn make_chunk(conv_id: &str, text: &str) -> ChatStreamChunk {
    ChatStreamChunk {
        kind: String::new(),
        conversation_id: conv_id.into(),
        request_id: "req_1".into(),
        response_id: "r_1".into(),
        text: text.into(),
        delta: text.into(),
        thoughts: String::new(),
        thoughts_delta: String::new(),
        status_text: String::new(),
        tool_activities: Vec::new(),
        artifacts: Vec::new(),
        follow_up: None,
        elicitations: None,
        confirmation_request: None,
        target_device_name: String::new(),
        title: String::new(),
        model: String::new(),
        model_display_name: String::new(),
        memory_saved: false,
        segment_breaks: Vec::new(),
        collapsed_browsers: Vec::new(),
        model_files: Vec::new(),
        done: false,
    }
}

#[test]
fn merge_tool_activity_preserves_enriched_fields_against_sparse_chunk() {
    let mut existing = RemoteToolActivity {
        id: "call_1".into(),
        name: "Replacing file content".into(),
        tool_name: "replace_file_content".into(),
        detail: "main.rs — fix bug".into(),
        command: "replace_file_content /tmp/main.rs\n- old\n+ new".into(),
        output: "@@ L1-L2 @@\n- old\n+ new".into(),
        duration_ms: 42,
        ..Default::default()
    };
    let sparse = RemoteToolActivity {
        id: "call_1".into(),
        name: "Replacing file content".into(),
        explanation: "fix bug".into(),
        policy_blocked: true,
        ..Default::default()
    };
    merge_tool_activity(&mut existing, &sparse);
    assert_eq!(existing.tool_name, "replace_file_content");
    assert!(existing.command.contains("- old"));
    assert!(existing.output.contains("+ new"));
    assert_eq!(existing.detail, "main.rs — fix bug");
    assert_eq!(existing.explanation, "fix bug");
    assert!(!existing.policy_blocked);
}

#[test]
fn parse_mcp_display_extracts_local_subagent_fields() {
    let act = RemoteToolActivity {
        name: "Running MCP tool".into(),
        tool_name: "execute_mcp".into(),
        command: r#"{"server":"local-subagent","tool":"gemini_remote_run","arguments":{"prompt":"Audit all files","model":"pro","thinking_level":"high","working_directory":"/repo","job_id":"job_1"}}"#.into(),
        ..Default::default()
    };
    let info = parse_mcp_display(&act).expect("mcp info");
    assert_eq!(info.headline, "local-subagent/gemini_remote_run");
    assert_eq!(info.prompt.as_deref(), Some("Audit all files"));
    assert!(
        info.meta_fields
            .iter()
            .any(|(k, v)| k == "Model" && v == "pro")
    );
    assert!(
        info.meta_fields
            .iter()
            .any(|(k, v)| k == "Directory" && v == "/repo")
    );
}

#[test]
fn diff_classifier_and_target_file_extraction() {
    let act = RemoteToolActivity {
        tool_name: "replace_file_content".into(),
        command: "replace_file_content /home/u/app.rs (L10-L12)\n- let x = 1;\n+ let x = 2;".into(),
        ..Default::default()
    };
    assert_eq!(
        extract_edit_target_file(&act).as_deref(),
        Some("/home/u/app.rs")
    );
    assert!(looks_like_diff(&act.command));
    assert_eq!(classify_diff_line("- let x = 1;"), DiffLineKind::Removed);
    assert_eq!(classify_diff_line("+ let x = 2;"), DiffLineKind::Added);
    assert_eq!(classify_diff_line("@@ L10-L12 @@"), DiffLineKind::Header);
}

#[test]
fn background_stream_confirmation_marks_pending_or_auto_approves() {
    let (mut app, _) = App::new(true);
    app.conversations = vec![
        ConversationSummary {
            conversation_id: "c_bg".into(),
            title: "Background Chat".into(),
            ..Default::default()
        },
        ConversationSummary {
            conversation_id: "c_fg".into(),
            title: "Foreground Chat".into(),
            ..Default::default()
        },
    ];
    app.active_conv_id = Some("c_bg".into());
    app.is_streaming = true;
    let orig_seq = app.stream_seq;
    let (_t, handle) = Task::<Message>::none().abortable();
    app.stream_abort_handle = Some(handle);
    app.streaming_req_id = "req_bg".into();

    // Switch away so c_bg detaches into bg_streams.
    let _ = app.update(Message::SelectConversation(
        "c_fg".into(),
        "Foreground Chat".into(),
    ));
    assert!(app.bg_streams.contains_key(&orig_seq));

    // Case 1: auto_approve OFF -> Done with confirmation marks c_bg as needing approval.
    app.auto_approve_confirmations = false;
    let mut done_chunk = make_chunk("c_bg", "Waiting...");
    done_chunk.confirmation_request = Some(make_confirmation("Allow"));
    let _ = app.update(Message::StreamReceived(
        orig_seq,
        StreamEvent::Done(Box::new(done_chunk)),
    ));
    assert!(app.is_conv_needing_approval(&app.conversations[0]));
    assert!(app.pending_approval_convs.contains("c_bg"));

    // Case 2: auto_approve ON -> TurnsLoaded with confirmation auto-approves & clears pending flag.
    app.auto_approve_confirmations = true;
    app.active_conv_id = Some("c_bg".into());
    let turns_resp = ListTurnsResponse {
        turns: vec![ConversationTurn {
            conversation_id: "c_bg".into(),
            user_text: "run".into(),
            model_text: "waiting".into(),
            request_id: "req_bg_2".into(),
            response_id: "r_bg_2".into(),
            confirmation_request: Some(make_confirmation("Allow")),
            ..Default::default()
        }],
    };
    let _ = app.update(Message::TurnsLoaded(
        app.conv_load_seq,
        "c_bg".into(),
        Ok(turns_resp),
    ));
    assert!(!app.pending_approval_convs.contains("c_bg"));
    assert!(app.is_streaming);
}

#[test]
fn folder_approval_flag_detects_waiting_subagent() {
    let (mut app, _) = App::new(true);
    app.conversations = vec![
        ConversationSummary {
            conversation_id: "c_parent".into(),
            title: "Parent".into(),
            ..Default::default()
        },
        ConversationSummary {
            conversation_id: "c_child".into(),
            title: "Subagent".into(),
            parent_conversation_id: "c_parent".into(),
            ..Default::default()
        },
    ];
    app.pending_approval_convs.insert("c_child".into());
    assert!(app.is_conv_needing_approval(&app.conversations[1]));
    assert!(!app.is_conv_needing_approval(&app.conversations[0]));
    let refs: Vec<&ConversationSummary> = app.conversations.iter().collect();
    let (_top, children_map, _orphans) = crate::sidebar::group_subagents_into_folders(&refs);
    let child_needs = children_map
        .get("c_parent")
        .map(|kids| kids.iter().any(|c| app.is_conv_needing_approval(c)))
        .unwrap_or(false);
    assert!(child_needs);
}

#[test]
fn send_while_streaming_and_long_press_queue_then_auto_dispatch() {
    let (mut app, _) = App::new(true);
    app.conversations = vec![
        ConversationSummary {
            conversation_id: "c_1".into(),
            title: "Chat 1".into(),
            ..Default::default()
        },
        ConversationSummary {
            conversation_id: "c_sub".into(),
            title: "Subagent".into(),
            parent_conversation_id: "c_1".into(),
            in_progress: true,
            ..Default::default()
        },
    ];
    app.active_conv_id = Some("c_1".into());
    app.is_streaming = true;
    app.composer = iced::widget::text_editor::Content::with_text("follow-up 1");

    // Sending while streaming queues instead of dropping.
    let _ = app.update(Message::SendPrompt);
    assert_eq!(app.queued.items("c_1").len(), 1);
    assert_eq!(app.queued.items("c_1")[0].raw_text, "follow-up 1");
    assert!(app.composer.text().trim().is_empty());

    // Stream finishes, but subagent is still running -> must NOT auto-dispatch yet.
    let seq = app.stream_seq;
    let _ = app.update(Message::StreamReceived(
        seq,
        StreamEvent::Done(Box::new(make_chunk("c_1", "Done parent"))),
    ));
    assert!(!app.is_streaming);
    assert_eq!(app.queued.items("c_1").len(), 1);

    // Long-press when idle also queues a second message.
    app.composer = iced::widget::text_editor::Content::with_text("follow-up 2");
    let _ = app.update(Message::SendBtnPressed);
    let hold_seq = app.queued.send_hold_seq;
    let _ = app.update(Message::SendHoldElapsed(hold_seq));
    assert_eq!(app.queued.items("c_1").len(), 2);
    assert_eq!(app.queued.items("c_1")[1].raw_text, "follow-up 2");

    // ConversationsLoaded shows subagent finished -> auto-dispatches FIFO item #1 ("follow-up 1").
    let _ = app.update(Message::ConversationsLoaded(Ok(ListConversationsResponse {
        conversations: vec![
            ConversationSummary {
                conversation_id: "c_1".into(),
                title: "Chat 1".into(),
                in_progress: false,
                ..Default::default()
            },
            ConversationSummary {
                conversation_id: "c_sub".into(),
                title: "Subagent".into(),
                parent_conversation_id: "c_1".into(),
                in_progress: false,
                ..Default::default()
            },
        ],
        next_page_token: String::new(),
    })));
    assert!(app.is_streaming);
    assert_eq!(app.queued.items("c_1").len(), 1);
    assert_eq!(app.queued.items("c_1")[0].raw_text, "follow-up 2");
}

#[test]
fn apply_chunk_merges_tool_activities_losslessly() {
    let (mut app, _) = App::new(true);
    app.active_conv_id = Some("c_1".into());
    app.is_streaming = true;
    app.messages.push(ChatMessage::model(
        String::new(),
        String::new(),
        "Gemini".into(),
    ));

    let mut chunk1 = make_chunk("c_1", "");
    chunk1.tool_activities = vec![RemoteToolActivity {
        id: "call_42".into(),
        name: "Replacing file content".into(),
        tool_name: "replace_file_content".into(),
        command: "replace_file_content /tmp/x.rs\n- a\n+ b".into(),
        output: "- a\n+ b".into(),
        ..Default::default()
    }];
    let seq = app.stream_seq;
    let _ = app.update(Message::StreamReceived(
        seq,
        StreamEvent::Chunk(Box::new(chunk1)),
    ));

    // Subsequent sparse chunk with same ID must not wipe command/output/tool_name.
    let mut chunk2 = make_chunk("c_1", "Updated");
    chunk2.tool_activities = vec![RemoteToolActivity {
        id: "call_42".into(),
        name: "Replacing file content".into(),
        explanation: "Updated x.rs".into(),
        ..Default::default()
    }];
    let _ = app.update(Message::StreamReceived(
        seq,
        StreamEvent::Chunk(Box::new(chunk2)),
    ));

    let acts = &app.messages[0].tool_activities;
    assert_eq!(acts.len(), 1);
    assert_eq!(acts[0].tool_name, "replace_file_content");
    assert!(acts[0].command.contains("- a"));
    assert!(acts[0].output.contains("+ b"));
    assert_eq!(acts[0].explanation, "Updated x.rs");
}

#[test]
fn short_click_send_survives_global_button_released_and_drag_off_cancels() {
    use iced::{Event, mouse};

    let (mut app, _) = App::new(true);
    app.active_conv_id = Some("c_1".into());
    app.composer = iced::widget::text_editor::Content::with_text("quick send");

    // Global ButtonReleased arriving before SendBtnReleased must NOT drop the click.
    let _ = app.update(Message::SendBtnPressed);
    let _ = app.update(Message::RuntimeEvent(Event::Mouse(
        mouse::Event::ButtonReleased(mouse::Button::Left),
    )));
    let _ = app.update(Message::SendBtnReleased);
    assert!(app.is_streaming);
    assert!(app.queued.items("c_1").is_empty());

    // Dragging off the button cancels the hold so release neither sends nor queues.
    app.is_streaming = false;
    app.composer = iced::widget::text_editor::Content::with_text("dragged off");
    let _ = app.update(Message::SendBtnPressed);
    let _ = app.update(Message::SendBtnHovered(false));
    let _ = app.update(Message::SendBtnReleased);
    assert!(!app.is_streaming);
    assert!(app.queued.items("c_1").is_empty());
    assert_eq!(app.composer.text().trim(), "dragged off");

    // Long-press queues once and subsequent release does NOT double-send.
    app.queued.send_btn_hovered = true;
    let _ = app.update(Message::SendBtnPressed);
    let hold_seq = app.queued.send_hold_seq;
    let _ = app.update(Message::SendHoldElapsed(hold_seq));
    let _ = app.update(Message::SendBtnReleased);
    assert!(!app.is_streaming);
    assert!(!app.queued.send_btn_hovered);
    assert_eq!(app.queued.items("c_1").len(), 1);
    assert_eq!(app.queued.items("c_1")[0].raw_text, "dragged off");
}

#[test]
fn conversation_deleted_and_probe_error_clean_up_state() {
    let (mut app, _) = App::new(true);
    app.conversations = vec![ConversationSummary {
        conversation_id: "c_del".into(),
        title: "To Delete".into(),
        ..Default::default()
    }];
    app.pending_approval_convs.insert("c_del".into());
    app.probed_waiting_convs.insert(("c_del".into(), 12345));
    app.last_turn_ids
        .insert("c_del".into(), ("req_old".into(), "resp_old".into()));
    app.queued
        .enqueue("c_del".into(), "queued text".into(), None, Vec::new());

    // Transient probe error must clear probed_waiting_convs so next poll retries.
    let _ = app.update(Message::BackgroundApprovalProbeLoaded(
        "c_del".into(),
        Err("rpc timeout".into()),
    ));
    assert!(!app.probed_waiting_convs.iter().any(|(id, _)| id == "c_del"));

    // Deleting the conversation clears all pending/probed/last_turn_ids/queued state.
    app.probed_waiting_convs.insert(("c_del".into(), 99999));
    let _ = app.update(Message::ConversationDeleted(Ok("c_del".into())));
    assert!(!app.pending_approval_convs.contains("c_del"));
    assert!(!app.probed_waiting_convs.iter().any(|(id, _)| id == "c_del"));
    assert!(!app.last_turn_ids.contains_key("c_del"));
    assert!(app.queued.items("c_del").is_empty());
}
