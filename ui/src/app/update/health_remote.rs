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
    pub(super) fn update_health_remote(&mut self, message: Message) -> Result<Task<Message>, Message> {
        let mut unhandled: Option<Message> = None;
        let task = (|| -> Task<Message> {
            match message {
            Message::HealthLoaded(Ok(h)) => {
                self.daemon_connecting = false;
                self.daemon_connected = h.ok;
                self.daemon_label = if h.ok {
                    h.device_name.clone()
                } else {
                    t(self.locale, "Daemon unhealthy").into()
                };
                if h.ok && !h.device_id.is_empty() && self.remote_status.device_id.is_empty() {
                    self.remote_status.device_id = h.device_id;
                    if self.remote_status.device_name.is_empty() {
                        self.remote_status.device_name = h.device_name;
                    }
                    self.ensure_selected_device();
                } else {
                    self.rebuild_cached_remote_devices();
                }
                Task::none()
            }
            Message::HealthLoaded(Err(e)) => {
                self.daemon_connecting = false;
                self.daemon_connected = false;
                self.daemon_label = t(self.locale, "Daemon disconnected").into();
                self.error_banner = Some(match self.locale {
                    Locale::Ko => format!(
                        "{e}\nStart the daemon with `systemctl --user start gemini-remote.service`."
                    ),
                    Locale::En => format!(
                        "{e}\nStart the daemon with `systemctl --user start gemini-remote.service`."
                    ),
                    Locale::Ja => format!(
                        "{e}\n`systemctl --user start gemini-remote.service` でデーモンを起動してください。"
                    ),
                    Locale::Zh => format!(
                        "{e}\n请运行 `systemctl --user start gemini-remote.service` 启动守护进程。"
                    ),
                    Locale::Ru => format!(
                        "{e}\nЗапустите демон командой `systemctl --user start gemini-remote.service` (или `gemini-session <профиль>`)."
                    ),
                });
                Task::none()
            }
            Message::ProfileLoaded(Ok(p)) => {
                self.profile = p;
                Task::none()
            }
            Message::ProfileLoaded(Err(_)) => Task::none(),
            Message::AvatarLoaded(Ok(bytes)) => {
                if !bytes.is_empty() {
                    self.avatar_handle = Some(image::Handle::from_bytes(bytes));
                }
                Task::none()
            }
            Message::AvatarLoaded(Err(_)) => Task::none(),
            Message::ModelsLoaded(Ok(res)) => {
                self.models_loading = false;
                self.mode_picker_title = res.mode_picker_title;
                if self.profile.tier.is_empty() && !res.tier.is_empty() {
                    self.profile.tier = res.tier;
                }
                self.models = res.models;
                let keep_valid = self
                    .selected_model_id
                    .as_ref()
                    .is_some_and(|id| self.models.iter().any(|m| &m.id == id));
                if !keep_valid {
                    self.selected_model_id = self
                        .picker_models()
                        .first()
                        .map(|m| m.id.clone());
                }
                Task::none()
            }
            Message::ModelsLoaded(Err(_)) => {
                self.models_loading = false;
                Task::none()
            }
            Message::BotsLoaded(Ok(res)) => {
                self.bots_loading = false;
                self.bots = res.bots;
                Task::none()
            }
            Message::BotsLoaded(Err(_)) => {
                self.bots_loading = false;
                Task::none()
            }
            Message::DevicesLoaded(Ok(res)) => {
                self.devices = res.devices;
                self.ensure_selected_device();
                Task::none()
            }
            Message::DevicesLoaded(Err(_)) => Task::none(),
            Message::RemoteStatusLoaded(Ok(snap)) => {
                let device_name = snap.device_name.clone();
                self.sync_remote_in_progress_from_status(&snap.running_sessions);
                self.remote_status = snap;
                self.ensure_selected_device();
                self.recover_daemon_if_disconnected(&device_name)
            }
            Message::RemoteStatusLoaded(Err(_)) => Task::none(),
            Message::ComputerUse(msg) => self.update_computer_use(msg),
            Message::RemoteEventReceived(ev) => match ev {
                RemoteEvent::Connected => {
                    let was_disconnected = !self.live_stream_connected;
                    self.live_stream_connected = true;
                    if was_disconnected {
                        let mut tasks = vec![
                            Task::perform(ipc::get_remote_status(), Message::RemoteStatusLoaded),
                            self.reload_conversations(),
                        ];
                        if self.active_section == ActiveSection::Chat
                            && self.active_conv_id.is_some()
                            && !self.is_streaming
                            && !self.refreshing_conversation
                            && !self.loading_history
                        {
                            tasks.push(self.refresh_active_conversation(false));
                        }
                        return Task::batch(tasks);
                    }
                    Task::none()
                }
                RemoteEvent::Disconnected => {
                    self.live_stream_connected = false;
                    Task::none()
                }
                RemoteEvent::Status(snap) => {
                    self.live_stream_connected = true;
                    let device_name = snap.device_name.clone();
                    self.sync_remote_in_progress_from_status(&snap.running_sessions);
                    self.remote_status = snap;
                    self.ensure_selected_device();
                    self.recover_daemon_if_disconnected(&device_name)
                }
                RemoteEvent::Tool(tool_ev) => {
                    if tool_ev.phase == "status_changed" {
                        if tool_ev.tool_name == "conversations_updated" {
                            let reload_list = self.reload_conversations();
                            if self.active_section == ActiveSection::Chat
                                && !self.is_streaming
                                && let Some(active_id) = self.active_conv_id.clone()
                                && (tool_ev.session_id.is_empty() || tool_ev.session_id == active_id)
                            {
                                self.arm_pending_final_sync(&active_id);
                            }
                            if should_auto_refresh_conversation(
                                self.active_conv_id.as_deref(),
                                &tool_ev.session_id,
                                self.active_section == ActiveSection::Chat,
                                self.is_streaming,
                                self.refreshing_conversation || self.loading_history,
                                self.last_conv_refresh_at,
                                Instant::now(),
                                AUTO_REFRESH_COOLDOWN,
                            ) {
                                return Task::batch([
                                    reload_list,
                                    self.refresh_active_conversation(false),
                                ]);
                            }
                            return reload_list;
                        }
                        if let Some(task_name) = tool_ev.tool_name.strip_prefix("scheduled_task:") {
                            self.show_toast(format!(
                                "{}: {task_name}",
                                t(self.locale, "Scheduled task finished")
                            ));
                            return Task::batch([
                                self.reload_conversations(),
                                Task::perform(ipc::list_schedules(), Message::SchedulesLoaded),
                            ]);
                        }
                        return Task::none();
                    }
                    let is_turn_ended =
                        matches!(tool_ev.phase.as_str(), "turn_completed" | "session_ended");
                    let turn_session_id = if is_turn_ended {
                        tool_ev.session_id.clone()
                    } else {
                        String::new()
                    };
                    let session_is_new = !tool_ev.session_id.is_empty()
                        && !self
                            .conversations
                            .iter()
                            .any(|c| c.conversation_id == tool_ev.session_id);
                    let mut reload_for_new_session = false;
                    match tool_ev.phase.as_str() {
                        "session_connected" => {
                            if session_is_new {
                                reload_for_new_session = true;
                            }
                        }
                        "started" | "start" => {
                            self.remote_status.current_tool = tool_ev.tool_name.clone();
                            self.remote_status.current_tool_args = tool_ev.args_brief.clone();
                            if !tool_ev.session_id.is_empty()
                                && tool_ev.tool_name != "remote_session"
                            {
                                self.remote_in_progress_convs
                                    .insert(tool_ev.session_id.clone());
                                if session_is_new {
                                    reload_for_new_session = true;
                                }
                            }
                        }
                        "finished" | "done" | "error" => {
                            self.remote_status.current_tool.clear();
                            self.remote_status.current_tool_args.clear();
                        }
                        "session_ended" | "turn_completed" => {
                            self.remote_status.current_tool.clear();
                            self.remote_status.current_tool_args.clear();
                            if !tool_ev.session_id.is_empty() {
                                self.remote_in_progress_convs.remove(&tool_ev.session_id);
                                for c in &mut self.conversations {
                                    if c.conversation_id == tool_ev.session_id {
                                        c.in_progress = false;
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                    const MAX_RECENT_TOOL_EVENTS: usize = 20;
                    let event_session_id = tool_ev.session_id.clone();
                    let is_tool_progress = matches!(
                        tool_ev.phase.as_str(),
                        "started" | "start" | "finished" | "done" | "error"
                    );
                    // Live-enrich matching tool card in the active conversation immediately so
                    // command/MCP args/output/duration appear without waiting for the next Robin SSE chunk.
                    if is_tool_progress
                        && self.active_conv_id.as_deref() == Some(event_session_id.as_str())
                    {
                        let ev_is_mcp = tool_ev.tool_name == "execute_mcp"
                            || tool_ev.tool_name.contains('/')
                            || tool_ev.tool_name.starts_with("gemini_remote_")
                            || tool_ev.tool_name.starts_with("swarm_");
                        let ev_is_shell = matches!(
                            tool_ev.tool_name.as_str(),
                            "run_command" | "execute_command" | "bash" | "shell"
                        );
                        'outer: for msg in self.messages.iter_mut().rev().take(3) {
                            let target = if !tool_ev.call_id.is_empty()
                                && msg.tool_activities.iter().any(|a| a.id == tool_ev.call_id)
                            {
                                msg.tool_activities
                                    .iter_mut()
                                    .find(|a| a.id == tool_ev.call_id)
                            } else {
                                // Fallback when Robin's card id differs from daemon call_id:
                                // match the newest un-enriched card of the same tool family.
                                msg.tool_activities.iter_mut().rev().find(|a| {
                                    if !a.command.is_empty() && !a.output.is_empty() {
                                        return false;
                                    }
                                    let a_is_mcp = crate::tool_inspector::is_mcp_tool(a);
                                    let a_name_l = a.name.to_ascii_lowercase();
                                    let a_is_shell = a.tool_name == "run_command"
                                        || a_name_l.contains("running command")
                                        || a_name_l.contains("выполнение команды");
                                    if ev_is_mcp {
                                        a_is_mcp
                                    } else if ev_is_shell {
                                        a_is_shell
                                    } else {
                                        !tool_ev.tool_name.is_empty()
                                            && (a.tool_name == tool_ev.tool_name
                                                || a.tool_name.is_empty())
                                    }
                                })
                            };
                            if let Some(act) = target {
                                act.policy_blocked = false;
                                if !tool_ev.call_id.is_empty() && act.id != tool_ev.call_id {
                                    act.id = tool_ev.call_id.clone();
                                }
                                if (act.tool_name.is_empty() || act.tool_name == "execute_mcp")
                                    && !tool_ev.tool_name.is_empty()
                                {
                                    act.tool_name = tool_ev.tool_name.clone();
                                }
                                if act.command.is_empty() && !tool_ev.command.is_empty() {
                                    act.command = tool_ev.command.clone();
                                }
                                if !tool_ev.args_brief.is_empty() {
                                    if act.summary.is_empty() {
                                        act.summary = tool_ev.args_brief.clone();
                                    }
                                    if act.detail.is_empty() {
                                        act.detail = tool_ev.args_brief.clone();
                                    }
                                }
                                if !tool_ev.output.is_empty() {
                                    act.output = tool_ev.output.clone();
                                }
                                if act.detail.is_empty() && !tool_ev.detail.is_empty() {
                                    act.detail = tool_ev.detail.clone();
                                }
                                if tool_ev.duration_ms > 0 {
                                    act.duration_ms = tool_ev.duration_ms;
                                }
                                if tool_ev.failed || tool_ev.phase == "error" {
                                    act.failed = true;
                                }
                                if act.viewed_images.is_empty() && !tool_ev.viewed_images.is_empty()
                                {
                                    act.viewed_images = tool_ev.viewed_images.clone();
                                }
                                if act.search_results.is_empty()
                                    && !tool_ev.search_results.is_empty()
                                {
                                    act.search_results = tool_ev.search_results.clone();
                                }
                                break 'outer;
                            }
                        }
                    }
                    let mut slim_ev = tool_ev;
                    slim_ev.output.clear();
                    self.remote_status.recent_events.push(slim_ev);
                    if self.remote_status.recent_events.len() > MAX_RECENT_TOOL_EVENTS {
                        let excess = self.remote_status.recent_events.len() - MAX_RECENT_TOOL_EVENTS;
                        self.remote_status.recent_events.drain(..excess);
                    }
                    if is_tool_progress
                        && should_auto_refresh_conversation(
                            self.active_conv_id.as_deref(),
                            &event_session_id,
                            self.active_section == ActiveSection::Chat,
                            self.is_streaming,
                            self.refreshing_conversation || self.loading_history,
                            self.last_conv_refresh_at,
                            Instant::now(),
                            AUTO_REFRESH_COOLDOWN,
                        )
                    {
                        return self.refresh_active_conversation(false);
                    }
                    if is_turn_ended {
                        if self.active_section == ActiveSection::Chat
                            && !self.is_streaming
                            && let Some(active_id) = self.active_conv_id.clone()
                            && (turn_session_id.is_empty() || turn_session_id == active_id)
                        {
                            // Always arm post-turn settle window: the final report text is often
                            // committed 2-15s after tool execution / session_ended.
                            self.arm_pending_final_sync(&active_id);
                        }
                        if should_auto_refresh_conversation(
                            self.active_conv_id.as_deref(),
                            &turn_session_id,
                            self.active_section == ActiveSection::Chat,
                            self.is_streaming,
                            self.refreshing_conversation || self.loading_history,
                            self.last_conv_refresh_at,
                            Instant::now(),
                            Duration::ZERO,
                        ) {
                            self.last_conv_list_refresh_at = Some(Instant::now());
                            return Task::batch([
                                self.reload_conversations(),
                                self.refresh_active_conversation(false),
                            ]);
                        }
                    }
                    if reload_for_new_session {
                        let now = Instant::now();
                        let cooldown_ok = self
                            .last_conv_list_refresh_at
                            .is_none_or(|prev| now.duration_since(prev) >= Duration::from_secs(2));
                        if cooldown_ok {
                            self.last_conv_list_refresh_at = Some(now);
                            return self.reload_conversations();
                        }
                    }
                    Task::none()
                }
            },
            Message::ToggleDeviceMenu => {
                self.device_menu_open = !self.device_menu_open;
                if self.device_menu_open {
                    self.model_menu_open = false;
                }
                Task::none()
            }
            Message::CloseDeviceMenu => {
                self.device_menu_open = false;
                Task::none()
            }
            Message::SelectDevice(id) => {
                self.selected_device_id = Some(id);
                self.device_menu_open = false;
                Task::none()
            }
            Message::ToggleRemoteEnabled => {
                if self.remote_busy {
                    return Task::none();
                }
                self.remote_busy = true;
                let next = !self.remote_status.remote_enabled;
                let label = t(
                    self.locale,
                    if next {
                        "Remote control enabled"
                    } else {
                        "Remote control disabled"
                    },
                )
                .to_string();
                Task::perform(ipc::toggle_remote(next), move |res| {
                    Message::RemoteActionDone(label, res)
                })
            }
            Message::SyncRemoteRegistration => {
                if self.remote_busy {
                    return Task::none();
                }
                self.remote_busy = true;
                let msg = t(self.locale, "Device registration synced").to_string();
                Task::perform(ipc::register_remote(), move |res| {
                    Message::RemoteActionDone(msg, res)
                })
            }
            Message::PickRemoteFolder => {
                if self.remote_busy {
                    return Task::none();
                }
                Task::perform(
                    filepicker::pick_folder(self.locale),
                    Message::RemoteFolderPicked,
                )
            }
            Message::RemoteFolderPicked(Ok(Some(path))) => {
                self.remote_busy = true;
                let path_str = path.to_string_lossy().to_string();
                let msg = t(self.locale, "Allowed folder added").to_string();
                Task::perform(ipc::add_remote_folder(path_str), move |res| {
                    Message::RemoteActionDone(msg, res)
                })
            }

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
