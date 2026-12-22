use crate::chat_notify::ChatNotifyState;
use crate::diff_viewer::{compute_word_diff, path_breadcrumbs};
use crate::goals_panel::{
    DEFAULT_MAX_AUTO_TURNS, GoalsPanelState, build_continuation_prompt, count_steps,
    format_goal_context_prefix, reply_confirms_goal_verified, should_auto_continue,
};
use crate::i18n::Locale;
use crate::inspector_panel::{InspectorState, InspectorTab};
use crate::ipc_inspector::{GoalItem, GoalState, TaskInfo};
use crate::math_render::{MathNode, parse_math};
use crate::{App, Message};

#[test]
fn latex_mathbf_and_boldsymbol_render_greek_commands_not_raw_backslash() {
    let nodes = parse_math(r"120\mathbf{\lambda}(1 - e^{-\lambda}) + \boldsymbol{\alpha} + \mathit{\beta}");
    let bold_texts: Vec<&str> = nodes
        .iter()
        .filter_map(|n| match n {
            MathNode::Bold(s) => Some(s.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        bold_texts.iter().any(|s| s.contains('λ')),
        "expected λ inside Bold, got: {bold_texts:?}"
    );
    assert!(
        bold_texts.iter().all(|s| !s.contains("\\lambda") && !s.contains("\\alpha")),
        "raw backslash command leaked into Bold: {bold_texts:?}"
    );
    let var_texts: Vec<&str> = nodes
        .iter()
        .filter_map(|n| match n {
            MathNode::Var(s) => Some(s.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        var_texts.iter().any(|s| s.contains('β')),
        "expected β inside Var, got: {var_texts:?}"
    );
}

#[test]
fn chat_notify_default_and_per_chat_overrides_and_auto_approve_gate() {
    let mut cn = ChatNotifyState::default();
    assert!(!cn.is_enabled("c_1"));

    // Toggle individual chat on when default is off
    assert!(cn.toggle("c_1"));
    assert!(cn.is_enabled("c_1"));
    assert!(!cn.is_enabled("c_2"));

    // Approval alert suppressed when auto-approve is ON
    cn.notify_approval_needed("c_1", "Build", "k1", true, Locale::En);
    assert!(cn.test_log.lock().unwrap().is_empty());

    // Approval alert fires once when auto-approve is OFF (deduped on repeat)
    cn.notify_approval_needed("c_1", "Build", "k1", false, Locale::En);
    cn.notify_approval_needed("c_1", "Build", "k1", false, Locale::En);
    assert_eq!(cn.test_log.lock().unwrap().len(), 1);
    assert_eq!(
        cn.test_log.lock().unwrap()[0].1,
        "Approval required to continue"
    );

    // Finish alert fires and clears approval dedup
    cn.notify_chat_finished("c_1", "Build", Locale::Ru);
    assert_eq!(cn.test_log.lock().unwrap().len(), 2);
    assert_eq!(
        cn.test_log.lock().unwrap()[1].1,
        "Чат завершил работу"
    );

    // Default enabled makes all non-overridden chats notify; toggling one overrides it off
    cn.set_default_enabled(true);
    assert!(cn.is_enabled("c_2"));
    assert!(!cn.toggle("c_2"));
    assert!(!cn.is_enabled("c_2"));
    assert!(cn.is_enabled("c_3"));
}

#[test]
fn word_level_diff_highlights_only_changed_tokens() {
    let (old_s, new_s) = compute_word_diff(
        "let timeout = 30_u64;",
        "let timeout = 60_u64;",
    );
    let old_emph: String = old_s
        .iter()
        .filter(|s| s.emphasized)
        .map(|s| s.text.as_str())
        .collect();
    let new_emph: String = new_s
        .iter()
        .filter(|s| s.emphasized)
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(old_emph, "30_u64");
    assert_eq!(new_emph, "60_u64");

    let crumbs = path_breadcrumbs("/home/frixit/Projects/gemini-desktop-linux/ui/src/main.rs");
    assert_eq!(crumbs[0], "…");
    assert_eq!(crumbs.last().map(String::as_str), Some("main.rs"));
}

#[test]
fn goals_loop_auto_continue_respects_cap_pause_and_verification() {
    let mut st = GoalState {
        conversation_id: "c_goal".into(),
        main_goal: "Ship v2 cleanly".into(),
        auto_continue: true,
        goal_verified: false,
        max_auto_turns: 3,
        auto_turns_used: 0,
        items: vec![
            GoalItem {
                id: "1".into(),
                text: "Write code".into(),
                status: "done".into(),
                source: "user".into(),
            },
            GoalItem {
                id: "2".into(),
                text: "Run tests".into(),
                status: "in_progress".into(),
                source: "agent".into(),
            },
        ],
        ..GoalState::default()
    };

    assert_eq!(count_steps(&st), (1, 2));
    assert!(should_auto_continue(&st, false, false, false));
    assert!(!should_auto_continue(&st, true, false, false)); // paused
    assert!(!should_auto_continue(&st, false, true, false)); // error
    assert!(!should_auto_continue(&st, false, false, true)); // approval needed

    let prefix = format_goal_context_prefix(&st).expect("prefix");
    assert!(prefix.contains("Ship v2 cleanly"));
    assert!(prefix.contains("- [/] Run tests"));

    let cont = build_continuation_prompt(&st);
    assert!(cont.contains("Run tests"));

    // Mark all done, still unverified -> should ask to verify once
    st.items[1].status = "done".into();
    assert!(should_auto_continue(&st, false, false, false));
    let verify_prompt = build_continuation_prompt(&st);
    assert!(verify_prompt.contains("GOAL_VERIFIED"));
    assert!(reply_confirms_goal_verified("All checks pass. GOAL_VERIFIED"));
    assert!(!reply_confirms_goal_verified("This is not GOAL_VERIFIED yet"));
    assert!(!reply_confirms_goal_verified("Пока ещё не GOAL_VERIFIED"));

    // Verified + all done -> stop
    st.goal_verified = true;
    assert!(!should_auto_continue(&st, false, false, false));

    // Cap reached -> stop even if unverified
    st.goal_verified = false;
    st.auto_turns_used = 3;
    assert!(!should_auto_continue(&st, false, false, false));

    let mut panel = GoalsPanelState::default();
    let created = panel.ensure_mut("c_new");
    assert_eq!(created.max_auto_turns, DEFAULT_MAX_AUTO_TURNS);
}

#[test]
fn inspector_state_switches_tabs_and_expands_diff_gaps() {
    let mut st = InspectorState::default();
    st.tasks_by_conv.insert(
        "c_1".into(),
        vec![
            TaskInfo {
                id: "t1".into(),
                title: "cargo test".into(),
                status: "running".into(),
                ..TaskInfo::default()
            },
            TaskInfo {
                id: "t2".into(),
                title: "go vet".into(),
                status: "done".into(),
                ..TaskInfo::default()
            },
        ],
    );
    assert_eq!(st.running_tasks_for("c_1").len(), 1);
    st.open_task("t1".into());
    assert!(st.open);
    assert_eq!(st.active_tab, Some(InspectorTab::TaskOutput("t1".into())));

    st.open_file_diff("/tmp/a.rs".into());
    assert_eq!(
        st.active_tab,
        Some(InspectorTab::FileDiff("/tmp/a.rs".into()))
    );

    st.expand_gap("/tmp/a.rs".into(), 0, 10);
    st.expand_gap("/tmp/a.rs".into(), 0, 10);
    assert_eq!(st.expanded_diff_gaps.get(&("/tmp/a.rs".into(), 0)), Some(&20));

    st.close();
    assert!(!st.open);
}

#[test]
fn app_handles_refresh_usage_limits_and_bell_toggle_messages() {
    let (mut app, _) = App::new(false);
    app.active_conv_id = Some("c_test".into());
    let _ = app.update(Message::RefreshUsageLimits);
    assert!(app.toast.is_some());

    assert!(!app.chat_notify.is_enabled("c_test"));
    let _ = app.update(Message::ToggleChatNotify("c_test".into()));
    assert!(app.chat_notify.is_enabled("c_test"));

    let _ = app.update(Message::ToggleDefaultChatNotify);
    assert!(app.chat_notify.default_enabled);
}

#[test]
fn changed_files_collapse_review_all_pagination_and_inspector_resize() {
    let (mut app, _) = App::new(true);
    app.window_width = 1400.0;
    app.sidebar_open = true;
    app.sidebar_width = 284.0;

    // Changed files list starts collapsed and expands downward on toggle.
    assert!(!app.inspector.files_list_expanded);
    let _ = app.update(Message::ToggleChangedFilesList);
    assert!(app.inspector.files_list_expanded);

    // Review button opens ReviewAll mode.
    let _ = app.update(Message::OpenInspectorReviewAll);
    assert!(app.inspector.open);
    assert_eq!(app.inspector.active_tab, Some(InspectorTab::ReviewAll));

    // Pagination increments line budget cleanly for huge files.
    let initial = app.inspector.diff_line_limit(
        "/repo/huge.rs",
        crate::diff_viewer::REVIEW_ALL_INITIAL_LINES,
    );
    assert_eq!(initial, crate::diff_viewer::REVIEW_ALL_INITIAL_LINES);
    let _ = app.update(Message::ShowMoreDiffLines("/repo/huge.rs".into(), 250));
    assert_eq!(
        app.inspector.diff_line_limit("/repo/huge.rs", initial),
        initial + 250
    );

    // Dragging the right inspector resize splitter updates width within safe bounds.
    let _ = app.update(Message::StartInspectorResize);
    assert!(app.inspector_resizing);
    let _ = app.update(Message::InspectorResizeEvent(iced::Event::Mouse(
        iced::mouse::Event::CursorMoved {
            position: iced::Point::new(760.0, 300.0),
        },
    )));
    assert!((app.inspector_width - 640.0).abs() < 1.0);
    let _ = app.update(Message::InspectorResizeEvent(iced::Event::Mouse(
        iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left),
    )));
    assert!(!app.inspector_resizing);

    // Double-click resets inspector width to default.
    let _ = app.update(Message::ResetInspectorWidth);
    assert!((app.inspector_width - crate::inspector_panel::INSPECTOR_PANEL_WIDTH).abs() < 0.5);
}

