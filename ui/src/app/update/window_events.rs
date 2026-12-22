#![allow(clippy::result_large_err)]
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
    pub(super) fn update_window_events(&mut self, message: Message) -> Result<Task<Message>, Message> {
        let mut unhandled: Option<Message> = None;
        let task = (|| -> Task<Message> {
            match message {
            Message::WindowOpened(id) => {
                self.main_window = Some(id);
                self.sync_system_theme_if_needed();
                let mut tasks = Vec::new();
                if self.theme_mode == ThemeMode::System {
                    tasks.push(system::theme().map(Message::SystemThemeChanged));
                }
                tasks.push(self.preload_visible_images());
                if !self.messages.is_empty() {
                    tasks.push(Self::scroll_to_bottom());
                }
                Task::batch(tasks)
            }
            Message::WindowCloseRequested(id) => {
                if !self.secondary_window && self.close_to_tray && self.tray_available {
                    if self.main_window == Some(id) {
                        self.main_window = None;
                        self.release_hidden_window_caches();
                    }
                    window::close(id)
                } else {
                    self.quit_app()
                }
            }
            Message::WindowClosed(id) => {
                if self.main_window == Some(id) {
                    self.main_window = None;
                    self.release_hidden_window_caches();
                }
                Task::none()
            }
            Message::TrayEventReceived(ev) => match ev {
                tray::TrayEvent::Ready { available, updater } => {
                    self.tray_available = available;
                    self.tray_tx = updater;
                    if !available && self.main_window.is_none() {
                        return self.open_or_focus_window();
                    }
                    Task::none()
                }
                tray::TrayEvent::WatcherAvailabilityChanged(available) => {
                    self.tray_available = available;
                    Task::none()
                }
                tray::TrayEvent::Action(action) => match action {
                    tray::TrayAction::ShowWindow => self.open_or_focus_window(),
                    tray::TrayAction::ToggleWindow => {
                        if self.main_window.is_some() {
                            self.hide_window_to_tray()
                        } else {
                            self.open_or_focus_window()
                        }
                    }
                    tray::TrayAction::NewChat => {
                        let open = self.open_or_focus_window();
                        let chat = self.update_inner(Message::NewChat);
                        Task::batch([open, chat])
                    }
                    tray::TrayAction::ToggleRemote => {
                        self.update_inner(Message::ToggleRemoteEnabled)
                    }
                    tray::TrayAction::OpenSettings => {
                        let open = self.open_or_focus_window();
                        let settings = self.update_inner(Message::OpenSettingsModal);
                        Task::batch([open, settings])
                    }
                    tray::TrayAction::Quit => self.quit_app(),
                },
            },
            Message::ToggleCloseToTray => {
                self.close_to_tray = !self.close_to_tray;
                let enabled = self.close_to_tray;
                self.show_toast(t(
                    self.locale,
                    if enabled {
                        "Close to system tray enabled"
                    } else {
                        "Closing window will quit the app"
                    },
                ));
                Task::perform(
                    ipc::save_preferences(serde_json::json!({ "close_to_tray": enabled })),
                    Message::PreferencesSaved,
                )
            }
            Message::ToggleStartInTaskMode => {
                self.start_in_task_mode = !self.start_in_task_mode;
                self.apply_start_mode();
                let enabled = self.start_in_task_mode;
                self.show_toast(t(
                    self.locale,
                    if enabled {
                        "New chats will start in Task mode"
                    } else {
                        "New chats will keep the last mode you used"
                    },
                ));
                Task::perform(
                    ipc::save_preferences(serde_json::json!({ "start_in_task_mode": enabled })),
                    Message::PreferencesSaved,
                )
            }
            Message::ToggleSubagentFolderMode => {
                self.subagent_folder_mode = !self.subagent_folder_mode;
                let enabled = self.subagent_folder_mode;
                if enabled
                    && matches!(
                        self.conv_filter,
                        ConvFilter::AgentsOnly | ConvFilter::ChatsOnly
                    )
                {
                    self.conv_filter = ConvFilter::All;
                }
                self.show_toast(format!(
                    "{}: {}",
                    t(self.locale, "Subagent folders"),
                    t(self.locale, if enabled { "On" } else { "Off" })
                ));
                Task::perform(
                    ipc::save_preferences(serde_json::json!({ "subagent_folder_mode": enabled })),
                    Message::PreferencesSaved,
                )
            }
            Message::ToggleAutoApproveConfirmations => {
                self.auto_approve_confirmations = !self.auto_approve_confirmations;
                let enabled = self.auto_approve_confirmations;
                self.show_toast(format!(
                    "{}: {}",
                    t(self.locale, "Auto-approve confirmations"),
                    t(self.locale, if enabled { "On" } else { "Off" })
                ));
                let mut tasks = vec![Task::perform(
                    ipc::save_preferences(serde_json::json!({
                        "auto_approve_confirmations": enabled
                    })),
                    Message::PreferencesSaved,
                )];
                if enabled {
                    self.probed_waiting_convs.clear();
                    if !self.is_streaming
                        && !self.has_bg_stream_for_active_conv()
                        && let Some(last) = self.messages.last().filter(|m| m.role == Role::Model)
                        && let Some(conf) = last.confirmation_request.clone()
                    {
                        let cid = self.active_conv_id.as_deref().unwrap_or("");
                        let key = Self::confirmation_dedup_key(
                            cid,
                            &last.request_id,
                            &last.response_id,
                            &conf,
                            last.raw_text.len(),
                        );
                        if self.auto_approved_response_ids.insert(key) {
                            let approve_text = if conf.approve_text.trim().is_empty() {
                                t(self.locale, "Allow").to_string()
                            } else {
                                conf.approve_text
                            };
                            if let Some(last_mut) = self.messages.last_mut() {
                                last_mut.confirmation_request = None;
                            }
                            if let Some(cid) = self.active_conv_id.as_deref() {
                                self.pending_approval_convs.remove(cid);
                            }
                            self.show_toast(t(self.locale, "Auto-approved"));
                            tasks.push(self.dispatch_prompt(approve_text, Vec::new()));
                        }
                    }
                    tasks.push(self.reload_conversations());
                }
                Task::batch(tasks)
            }
            Message::ToggleAutoBindSubagentsToPC => {
                self.auto_bind_subagents_to_pc = !self.auto_bind_subagents_to_pc;
                let enabled = self.auto_bind_subagents_to_pc;
                self.show_toast(format!(
                    "{}: {}",
                    t(self.locale, "Auto-connect PC to subagents"),
                    t(self.locale, if enabled { "On" } else { "Off" })
                ));
                Task::perform(
                    ipc::save_preferences(serde_json::json!({
                        "auto_bind_subagents_to_pc": enabled
                    })),
                    Message::PreferencesSaved,
                )
            }
            Message::ToggleSubagentFolder(folder_id) => {
                if !self.expanded_subagent_folders.remove(&folder_id) {
                    self.expanded_subagent_folders.insert(folder_id);
                }
                Task::none()
            }
            Message::ToggleSubagentShowAll(folder_id) => {
                if !self.expanded_subagent_show_all.remove(&folder_id) {
                    self.expanded_subagent_show_all.insert(folder_id);
                }
                Task::none()
            }
            Message::Tick => {
                if self.voice_recorder.is_some() {
                    self.recording_seconds = self.recording_seconds.saturating_add(1);
                }
                if let Some((_, ttl)) = &mut self.toast {
                    if *ttl <= 1 {
                        self.toast = None;
                    } else {
                        *ttl -= 1;
                    }
                }
                self.inspector_poll_tick = self.inspector_poll_tick.wrapping_add(1);
                if self.inspector_poll_tick.is_multiple_of(2) {
                    let mut tasks = Vec::new();
                    if let Some(cid) = self.active_conv_id.clone() {
                        let has_running_bg = !self.inspector.running_tasks_for(&cid).is_empty();
                        if self.is_streaming || self.inspector.open || has_running_bg {
                            let gseq = self.goals.next_req_seq(&cid);
                            tasks.push(Task::perform(
                                ipc_inspector::list_conversation_tasks(cid.clone()),
                                Message::ConversationTasksLoaded,
                            ));
                            tasks.push(Task::perform(
                                ipc_inspector::get_conversation_goals(cid.clone()),
                                move |r| Message::GoalsLoaded(gseq, r),
                            ));
                            tasks.push(Task::perform(
                                ipc_inspector::get_conversation_diffs(cid),
                                Message::ConversationDiffsLoaded,
                            ));
                            if self.inspector.open
                                && let Some(inspector_panel::InspectorTab::TaskOutput(ref tid)) =
                                    self.inspector.active_tab
                            {
                                tasks.push(Task::perform(
                                    ipc_inspector::get_task_output(tid.clone()),
                                    Message::TaskOutputLoaded,
                                ));
                            }
                        }
                    }
                    if self.swarm.open {
                        tasks.push(Task::perform(
                            crate::ipc_swarm::list_swarms(),
                            Message::SwarmsListLoaded,
                        ));
                        if let Some(sid) = self.swarm.selected_swarm_id.clone() {
                            tasks.push(Task::perform(
                                crate::ipc_swarm::get_swarm_snapshot(sid),
                                |r| Message::SwarmSnapshotLoaded(r.map(Box::new)),
                            ));
                        }
                    }
                    if !tasks.is_empty() {
                        return Task::batch(tasks);
                    }
                }
                Task::none()
            }
            Message::OmarchyThemeChanged(generation) => {
                if self.theme_mode == ThemeMode::System && generation != self.palette.generation {
                    let next =
                        AppTheme::load_with_mode(self.theme_mode, self.system_dark_fallback);
                    self.set_palette(next);
                }
                Task::none()
            }
            Message::SystemThemeChanged(mode) => {
                self.system_dark_fallback = matches!(mode, iced::theme::Mode::Dark);
                if self.theme_mode == ThemeMode::System {
                    let next =
                        AppTheme::load_with_mode(self.theme_mode, self.system_dark_fallback);
                    self.set_palette(next);
                }
                Task::none()
            }
            Message::RuntimeEvent(ev) => match ev {
                Event::Window(window::Event::Resized(size)) => {
                    self.window_width = size.width;
                    self.window_height = size.height;
                    self.sidebar_width = clamp_sidebar_width(self.sidebar_width, self.window_width);
                    Task::none()
                }
                Event::Window(window::Event::FileHovered(_)) => {
                    self.file_hovering = true;
                    Task::none()
                }
                Event::Window(window::Event::FilesHoveredLeft | window::Event::Unfocused) => {
                    self.file_hovering = false;
                    Task::none()
                }
                Event::Window(window::Event::FileDropped(path)) => {
                    self.file_hovering = false;
                    if !path.is_file() {
                        self.show_toast(t(self.locale, "Directories cannot be attached"));
                        return Task::none();
                    }
                    let name = path
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.display().to_string());
                    if self.stage_attached_file(path) {
                        self.show_toast(format!(
                            "{}: {name}",
                            t(self.locale, "Attached file")
                        ));
                    }
                    Task::none()
                }
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key, modifiers, ..
                }) => {
                    if is_refresh_shortcut(&key, modifiers) {
                        return self.update_inner(Message::RefreshActiveConversation);
                    }
                    if modifiers.control() {
                        if let keyboard::Key::Character(ref ch) = key {
                            match ch.as_str() {
                                "n" | "N" => {
                                    if modifiers.shift() {
                                        return self.update_inner(Message::OpenNewWindow);
                                    }
                                    return self.update_inner(Message::NewChat);
                                }
                                "o" | "O" if modifiers.shift() => {
                                    return self.update_inner(Message::NewChat);
                                }
                                "b" | "B" => return self.update_inner(Message::ToggleSidebar),
                                "k" | "K" => return self.update_inner(Message::OpenSearchModal),
                                "q" | "Q" => return self.quit_app(),
                                "," => return self.update_inner(Message::OpenSettingsModal),
                                "6" | "^" if modifiers.shift() || ch.as_str() == "^" => {
                                    return self.update_inner(Message::StartScreenCaptureMode(
                                        capture::ScreenshotMode::Area,
                                    ));
                                }
                                _ => {}
                            }
                        }
                    } else if matches!(key, keyboard::Key::Named(keyboard::key::Named::Escape)) {
                        self.file_hovering = false;
                        if self.image_preview.is_some() {
                            self.image_preview = None;
                            return Task::none();
                        }
                        if self.computer_use.prompt.take().is_some() {
                            return Task::none();
                        }
                        if self.debug_info_msg_idx.is_some() {
                            self.debug_info_msg_idx = None;
                            return Task::none();
                        }
                        if self.canvas_preview.is_some() {
                            self.canvas_preview = None;
                            return Task::none();
                        }
                        if self.search_modal_open {
                            self.search_modal_open = false;
                            return Task::none();
                        }
                        if self.settings_modal_open {
                            self.settings_modal_open = false;
                            return Task::none();
                        }
                        if self.settings_menu_open {
                            self.settings_menu_open = false;
                            self.settings_theme_sub = false;
                            self.settings_lang_sub = false;
                            return Task::none();
                        }
                        if self.header_conv_menu_open {
                            self.header_conv_menu_open = false;
                            return Task::none();
                        }
                        if self.screenshot_menu_open {
                            self.screenshot_menu_open = false;
                            return Task::none();
                        }
                        if self.tools_menu_open {
                            self.tools_menu_open = false;
                            return Task::none();
                        }
                        if self.model_menu_open {
                            self.model_menu_open = false;
                            self.thinking_submenu_open = false;
                            return Task::none();
                        }
                        if self.device_menu_open {
                            self.device_menu_open = false;
                            return Task::none();
                        }
                        if self.more_menu_open {
                            self.more_menu_open = false;
                            return Task::none();
                        }
                        if self.filter_menu_open {
                            self.filter_menu_open = false;
                            return Task::none();
                        }
                        if self.conv_menu_target.is_some() {
                            self.conv_menu_target = None;
                            self.conv_menu_notebook_sub = false;
                            return Task::none();
                        }
                        if self.text_selection_ask.is_some()
                            || selectable_text::current_selection_snapshot().is_some()
                        {
                            self.text_selection_ask = None;
                            selectable_text::clear_selection_snapshot();
                            return Task::none();
                        }
                        if self
                            .queued
                            .editing
                            .as_ref()
                            .is_some_and(|(k, _, _)| k == &self.active_queue_key())
                        {
                            self.queued.cancel_edit();
                            return Task::none();
                        }
                        if self.reply_quote.is_some() {
                            self.reply_quote = None;
                            return Task::none();
                        }
                        if self.mention_query.is_some() {
                            self.mention_query = None;
                            return Task::none();
                        }
                        if self.renaming_conv_id.is_some() {
                            return self.update(Message::CancelRename);
                        }
                        if self.is_streaming {
                            return self.update(Message::AbortStream);
                        }
                    }
                    Task::none()
                }
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    if self.active_section == ActiveSection::Chat
                        && !self.settings_modal_open
                        && !self.search_modal_open
                        && !self.tos_modal_open
                    {
                        self.text_selection_ask = selectable_text::current_selection_snapshot();
                    } else {
                        self.text_selection_ask = None;
                    }
                    Task::none()
                }
                _ => Task::none(),
            },

            other => {
                unhandled = Some(other);
                Task::none()
            }
        }
        })();
        match unhandled {
            Some(m) => Err(m),
            None => Ok(task),
        }
    }
}
