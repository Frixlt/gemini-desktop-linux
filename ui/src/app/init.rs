#![allow(unused_imports)]
use super::*;
use crate::capture::VoiceRecorder;
use crate::i18n::{LanguagePref, Locale, t};
use crate::ipc::{
    AccountProfileInfo, AccountsListResponse, BardModeOption, BotSummary, BotsResponse,
    BrowserSettingsResponse, ChatStreamChunk, ChatStreamRequest, CollapsedBrowserBlock,
    ConversationSummary, ConversationTurn, DevicesResponse, ElicitationsGroup, FollowUpPrompt,
    GeminiQuotaResult, GeneratedImage, HealthResponse, ImportEntry, LibraryEntry, LibraryResponse,
    ListConversationsResponse, ListSkillsResponse, ListTurnsResponse, ModelsResponse,
    MonothreadConversation, MonothreadTopicCluster, Notebook, NotebooksResponse,
    ProxyConfigResponse, ProxyTestResponse, RecommendedSchedule, RegisteredDevice, RemoteEvent,
    RemoteSkill, RemoteStatusSnapshot, RemoteToolActivity, ResponseSegmentBreak,
    ScheduleRunResult, ScheduledTask, SchedulesResponse, SearchHit, SearchResponse, ShareResponse,
    StreamEvent, ToolConfirmation, TurnArtifact, TurnAttachment, UIPreferences, UsageInfo,
    UserProfile, VegaTaskActionRequest, VegaTaskActionResponse, VegaTaskRun,
};
use crate::theme::{AppTheme, ThemeMode, font_regular};
use crate::{
    capture, chat_notify, chat_view, computer_use, diff_viewer, filepicker, goals_panel, hotkey,
    i18n, icons, inspector_panel, ipc, ipc_inspector, loading, markdown_view, modals, pages,
    popovers, queued_messages, quick, selectable_text, sidebar, theme, tool_inspector, tray,
};
use iced::widget::{
    button, canvas, container, image, markdown, mouse_area, operation, row, space, stack,
    text_editor,
};
use iced::{
    Background, Border, Color, Element, Event, Fill, Length, Size, Subscription, Task, Theme,
    clipboard, event, keyboard, mouse, system, task, time, window,
};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

impl App {
    pub(crate) fn main_window_settings() -> window::Settings {
        window::Settings {
            size: Size::new(1240.0, 860.0),
            min_size: Some(Size::new(780.0, 560.0)),
            exit_on_close_request: false,
            platform_specific: window::settings::PlatformSpecific {
                application_id: "gemini-ui".into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn new(start_hidden: bool) -> (Self, Task<Message>) {
        Self::new_with_options(start_hidden, false, None)
    }

    pub(crate) fn new_with_options(
        start_hidden: bool,
        secondary_window: bool,
        initial_conv_id: Option<String>,
    ) -> (Self, Task<Message>) {
        let palette = AppTheme::load_with_mode(ThemeMode::System, false);
        let cached_iced_theme = palette.to_iced_theme();
        let language_pref = LanguagePref::System;
        let locale = language_pref.resolve();
        let (main_window, open_window_task) = if start_hidden {
            (None, Task::none())
        } else {
            let (id, task) = window::open(Self::main_window_settings());
            (Some(id), task.map(Message::WindowOpened))
        };
        let mut app = Self {
            palette,
            cached_iced_theme,
            theme_mode: ThemeMode::System,
            language_pref,
            locale,
            system_dark_fallback: false,
            daemon_connected: false,
            daemon_connecting: true,
            live_stream_connected: false,
            daemon_label: t(locale, "Connecting to daemon...").into(),
            profile: UserProfile::default(),
            avatar_handle: None,
            devices: Vec::new(),
            remote_status: RemoteStatusSnapshot::default(),
            computer_use: computer_use::UiState::default(),
            cached_remote_devices: Vec::new(),
            selected_device_id: None,
            device_menu_open: false,
            remote_busy: false,
            folder_input_draft: String::new(),
            usage_info: None,
            usage_loading: true,
            quota_info: None,
            skills: Vec::new(),
            skills_loading: false,
            skills_loaded: false,
            toggling_skill_id: None,
            import_entries: Vec::new(),
            imports_loading: false,
            imports_loaded: false,
            import_memory_draft: String::new(),
            deleting_import_id: None,
            branching_msg_idx: None,
            debug_info_msg_idx: None,
            sidebar_open: true,
            sidebar_width: SIDEBAR_DEFAULT_WIDTH,
            sidebar_resizing: false,
            sidebar_resize_hovered: false,
            sidebar_resize_start_width: None,
            inspector_width: inspector_panel::INSPECTOR_PANEL_WIDTH,
            inspector_resizing: false,
            inspector_resize_hovered: false,
            window_width: 1240.0,
            window_height: 820.0,
            sidebar_scroll_y: 0.0,
            chat_scrolled_up: false,
            chat_follow_anchor_y: 0.0,
            hovered_conv_id: None,
            active_section: ActiveSection::Chat,
            more_menu_open: false,
            filter_menu_open: false,
            conv_filter: ConvFilter::All,
            conv_menu_target: None,
            conv_menu_notebook_sub: false,
            search_modal_open: false,
            search_query: String::new(),
            search_hits: Vec::new(),
            search_loading: false,
            search_seq: 0,
            settings_modal_open: false,
            settings_menu_open: false,
            settings_theme_sub: false,
            settings_lang_sub: false,
            header_conv_menu_open: false,
            canvas_preview: None,
            image_preview: None,
            local_tz_offset_secs: detect_local_tz_offset_secs(),
            active_profile: ipc::active_profile(),
            accounts: Vec::new(),
            new_account_profile_draft: String::new(),
            account_action_busy: false,
            proxy_enabled: false,
            proxy_url_draft: String::new(),
            proxy_no_proxy_draft: String::new(),
            proxy_env_hint: String::new(),
            proxy_saving: false,
            proxy_testing: false,
            proxy_test_status: None,
            mode_picker_title: String::new(),
            models: Vec::new(),
            models_loading: true,
            selected_model_id: None,
            model_menu_open: false,
            thinking_level: THINKING_MEDIUM,
            thinking_submenu_open: false,
            tools_menu_open: false,
            screenshot_menu_open: false,
            selected_feature_mode: 0,
            personal_intelligence: false,
            custom_instructions_draft: String::new(),
            personalize_tab: "explore".into(),
            personalize_search: String::new(),
            mention_query: None,
            bots: Vec::new(),
            bots_loading: true,
            active_bot_id: None,
            notebooks: Vec::new(),
            notebooks_loading: true,
            editing_notebook: Notebook::default(),
            notebook_editor_open: false,
            notebook_notes_editor: text_editor::Content::new(),
            notebook_url_draft: String::new(),
            notebook_text_draft: String::new(),
            schedules: Vec::new(),
            recommended_schedules: Vec::new(),
            schedules_loading: true,
            sched_filter: "all".into(),
            sched_options_open: false,
            sched_title_draft: String::new(),
            sched_prompt_draft: String::new(),
            sched_type_draft: "daily".into(),
            sched_time_draft: "09:00".into(),
            running_schedule_id: None,
            library_items: Vec::new(),
            library_loading: false,
            library_filter: "all".into(),
            library_image_cache: HashMap::new(),
            library_image_sizes: HashMap::new(),
            library_image_bytes: 0,
            library_image_order: VecDeque::new(),
            failed_image_keys: HashSet::new(),
            failed_image_order: VecDeque::new(),
            inflight_image_keys: HashSet::new(),
            image_prompt_draft: String::new(),
            image_aspect: "1:1".into(),
            image_style: "Bento".into(),
            image_aspect_open: false,
            image_style_open: false,
            video_prompt_draft: String::new(),
            video_aspect: "16:9".into(),
            video_duration: "8s".into(),
            video_format: "video".into(),
            video_category: "all".into(),
            video_selected_template: None,
            conversations: Vec::new(),
            conversations_loading: true,
            conversations_next_page_token: None,
            loading_more_conversations: false,
            conv_list_seq: 0,
            active_conv_id: None,
            active_conv_is_agent: false,
            active_conv_is_monothread: false,
            monothread_conv_id: None,
            monothread_topic_clusters: Vec::new(),
            agent_runs: Vec::new(),
            agent_runs_open: false,
            active_project_id: None,
            active_title: String::new(),
            parent_request_id: String::new(),
            parent_response_id: String::new(),
            pending_scroll_request_id: None,
            messages: Vec::new(),
            message_feedback: HashMap::new(),
            renaming_conv_id: None,
            rename_draft: String::new(),
            composer: text_editor::Content::new(),
            composer_has_text: false,
            composer_mode: ComposerMode::Chat,
            attached_files: Vec::new(),
            attached_file_sizes: HashMap::new(),
            attached_image_thumbs: HashMap::new(),
            file_hovering: false,
            temporary_chat: false,
            screen_capturing: false,
            speak_to_window_pending: false,
            voice_recorder: None,
            voice_stopping: false,
            recording_seconds: 0,
            loading_history: false,
            refreshing_conversation: false,
            manual_refresh_in_flight: false,
            manual_refresh_pending: false,
            expanded_tool_cards: HashSet::new(),
            expanded_confirmation_msgs: HashSet::new(),
            last_cleared_confirmation: None,
            stream_started_at: None,
            last_stream_ended_at: None,
            turn_durations: load_turn_durations(),
            loading_phase: loading::STATIC_PHASE,
            loading_origin: None,
            loading_last_frame: None,
            last_conv_refresh_at: None,
            last_conv_list_refresh_at: None,
            preserve_scroll_on_turns_load: false,
            remote_in_progress_convs: HashSet::new(),
            pending_final_sync: None,
            browser_settings: BrowserSettingsResponse::default(),
            prev_browser_settings: None,
            text_selection_ask: None,
            chat_scroll_abs_y: 0.0,
            reply_quote: None,
            queued: queued_messages::QueuedMessagesState::default(),
            goals: goals_panel::GoalsPanelState::default(),
            inspector: inspector_panel::InspectorState::default(),
            swarm: crate::swarm_panel::SwarmPanelState::default(),
            pending_open_conv: None,
            chat_notify: chat_notify::ChatNotifyState::load(),
            inspector_poll_tick: 0,
            last_turn_ids: HashMap::new(),
            in_progress_pulse_phase: 0,
            conv_load_seq: 0,
            stream_seq: 0,
            next_stream_seq: 0,
            is_streaming: false,
            streaming_req_id: String::new(),
            stream_abort_handle: None,
            bg_streams: HashMap::new(),
            last_stream_reparse: None,
            last_stream_scroll: None,
            stream_markdown_dirty: false,
            stream_had_attachments: false,
            stream_temp_files: Vec::new(),
            welcome_glow_cache: canvas::Cache::new(),
            avatar_mask_cache: canvas::Cache::new(),
            usage_ring_cache: canvas::Cache::new(),
            main_window,
            close_to_tray: true,
            start_in_task_mode: false,
            start_mode_applied: false,
            subagent_folder_mode: false,
            auto_approve_confirmations: false,
            auto_bind_subagents_to_pc: false,
            auto_approved_response_ids: HashSet::new(),
            pending_approval_convs: HashSet::new(),
            probed_waiting_convs: HashSet::new(),
            known_subagent_ids: HashSet::new(),
            subagent_ids_seeded: false,
            expanded_subagent_folders: HashSet::new(),
            expanded_subagent_show_all: HashSet::new(),
            secondary_window,
            tray_available: false,
            tray_tx: None,
            error_banner: None,
            toast: None,
            tos_modal_open: false,
            tos_loading: false,
            tos_accepting: false,
            tos_data: None,
            tos_error: None,
        };

        let mut init_tasks = vec![
            open_window_task,
            system::theme().map(Message::SystemThemeChanged),
            Task::perform(ipc::health(), Message::HealthLoaded),
            Task::perform(ipc::get_profile(), Message::ProfileLoaded),
            Task::perform(ipc::get_avatar_bytes(), Message::AvatarLoaded),
            Task::perform(ipc::list_accounts(), Message::AccountsLoaded),
            Task::perform(ipc::get_proxy(), Message::ProxyLoaded),
            Task::perform(ipc::get_browser_settings(), Message::BrowserSettingsLoaded),
            Task::perform(ipc::get_preferences(), Message::PreferencesLoaded),
            Task::perform(ipc::get_usage(), Message::UsageLoaded),
            Task::perform(ipc::list_models(), Message::ModelsLoaded),
            Task::perform(ipc::list_bots(), Message::BotsLoaded),
            Task::perform(ipc::list_devices(), Message::DevicesLoaded),
            Task::perform(ipc::get_remote_status(), Message::RemoteStatusLoaded),
            Task::perform(ipc::list_conversations(60), Message::ConversationsLoaded),
            Task::perform(ipc::list_notebooks(), Message::NotebooksLoaded),
            Task::perform(ipc::list_schedules(), Message::SchedulesLoaded),
        ];
        if let Some(cid) = initial_conv_id.filter(|s| !s.is_empty()) {
            app.active_conv_id = Some(cid.clone());
            app.loading_history = true;
            app.conv_load_seq = app.conv_load_seq.wrapping_add(1);
            let seq = app.conv_load_seq;
            init_tasks.push(Task::perform(ipc::list_turns(cid.clone(), 50), move |res| {
                Message::TurnsLoaded(seq, cid, res)
            }));
        }
        (app, Task::batch(init_tasks))
    }

    pub(crate) fn title(&self, _window: window::Id) -> String {
        let suffix = match ipc::active_profile() {
            Some(p) => format!("Gemini [{p}]"),
            None => "Gemini".to_string(),
        };
        if self.active_title.is_empty() {
            suffix
        } else {
            format!("{} — {suffix}", self.active_title)
        }
    }

    pub(crate) fn theme(&self, _window: window::Id) -> Theme {
        self.cached_iced_theme.clone()
    }

}
