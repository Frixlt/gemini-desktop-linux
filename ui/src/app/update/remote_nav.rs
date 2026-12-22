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
    pub(super) fn update_remote_nav(&mut self, message: Message) -> Result<Task<Message>, Message> {
        let mut unhandled: Option<Message> = None;
        let task = (|| -> Task<Message> {
            match message {
            Message::RemoteFolderPicked(Ok(None)) => Task::none(),
            Message::RemoteFolderPicked(Err(e)) => {
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to select folder")
                ));
                Task::none()
            }
            Message::FolderDraftChanged(val) => {
                self.folder_input_draft = val;
                Task::none()
            }
            Message::AddRemoteFolderManual => {
                let raw = self.folder_input_draft.trim().to_string();
                if raw.is_empty() || self.remote_busy {
                    return Task::none();
                }
                self.remote_busy = true;
                self.folder_input_draft.clear();
                let msg = t(self.locale, "Allowed folder added").to_string();
                Task::perform(ipc::add_remote_folder(raw), move |res| {
                    Message::RemoteActionDone(msg, res)
                })
            }
            Message::RemoveRemoteFolder(path) => {
                if self.remote_busy {
                    return Task::none();
                }
                self.remote_busy = true;
                let msg = t(self.locale, "Allowed folder removed").to_string();
                Task::perform(ipc::remove_remote_folder(path), move |res| {
                    Message::RemoteActionDone(msg, res)
                })
            }
            Message::RemoteActionDone(toast_msg, Ok(snap)) => {
                self.remote_busy = false;
                self.remote_status = snap;
                self.ensure_selected_device();
                self.show_toast(toast_msg);
                Task::perform(ipc::list_devices(), Message::DevicesLoaded)
            }
            Message::RemoteActionDone(_, Err(e)) => {
                self.remote_busy = false;
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to update remote control")
                ));
                Task::none()
            }
            Message::NotebooksLoaded(Ok(res)) => {
                self.notebooks_loading = false;
                self.notebooks = res.notebooks;
                Task::none()
            }
            Message::NotebooksLoaded(Err(_)) => {
                self.notebooks_loading = false;
                Task::none()
            }
            Message::SchedulesLoaded(Ok(res)) => {
                self.schedules_loading = false;
                self.schedules = res.schedules;
                self.recommended_schedules = res.recommended;
                Task::none()
            }
            Message::SchedulesLoaded(Err(_)) => {
                self.schedules_loading = false;
                Task::none()
            }
            Message::LibraryLoaded(Ok(res)) => {
                self.library_loading = false;
                self.library_items = res.items;
                if self.main_window.is_some()
                    && matches!(
                        self.active_section,
                        ActiveSection::Library | ActiveSection::Images
                    )
                {
                    self.preload_library_images()
                } else {
                    Task::none()
                }
            }
            Message::LibraryLoaded(Err(_)) => {
                self.library_loading = false;
                Task::none()
            }
            Message::LibraryImageLoaded(id, Ok(bytes)) => {
                self.inflight_image_keys.remove(&id);
                if self.main_window.is_none() {
                    return Task::none();
                }
                if bytes.is_empty() {
                    self.record_failed_image_key(id);
                } else {
                    let bytes_len = bytes.len();
                    self.remove_failed_image_key(&id);
                    self.cache_library_image(id, bytes_len, image::Handle::from_bytes(bytes));
                }
                Task::none()
            }
            Message::LibraryImageLoaded(id, Err(_)) => {
                self.inflight_image_keys.remove(&id);
                self.record_failed_image_key(id);
                Task::none()
            }
            Message::RetryImageLoad(key, url) => {
                self.remove_failed_image_key(&key);
                if url.trim().is_empty() || !self.inflight_image_keys.insert(key.clone()) {
                    return Task::none();
                }
                Task::perform(ipc::fetch_library_image(url), move |r| {
                    Message::LibraryImageLoaded(key, r)
                })
            }
            Message::RetryLibraryImage(key) => {
                self.remove_failed_image_key(&key);
                if self.library_image_cache.contains_key(&key) {
                    return Task::none();
                }
                let Some(url) = self.resolve_image_url_for_key(&key) else {
                    return Task::none();
                };
                if url.trim().is_empty() || !self.inflight_image_keys.insert(key.clone()) {
                    return Task::none();
                }
                Task::perform(ipc::fetch_library_image(url), move |r| {
                    Message::LibraryImageLoaded(key, r)
                })
            }
            Message::PreferencesLoaded(Ok(prefs)) => {
                if !prefs.selected_model_id.is_empty() {
                    self.selected_model_id = Some(prefs.selected_model_id);
                }
                if prefs.thinking_level > 0 {
                    self.thinking_level = prefs.thinking_level;
                }
                let next_mode = ThemeMode::from_str(&prefs.theme_mode);
                if next_mode != self.theme_mode {
                    self.theme_mode = next_mode;
                    let next =
                        AppTheme::load_with_mode(self.theme_mode, self.system_dark_fallback);
                    self.set_palette(next);
                }
                let next_lang = LanguagePref::from_str(&prefs.language);
                self.language_pref = next_lang;
                self.locale = next_lang.resolve();
                self.personal_intelligence = prefs.personal_intelligence;
                self.custom_instructions_draft = prefs.custom_instructions;
                self.close_to_tray = prefs.close_to_tray;
                self.start_in_task_mode = prefs.start_in_task_mode;
                if !std::mem::replace(&mut self.start_mode_applied, true) {
                    self.apply_start_mode();
                }
                self.subagent_folder_mode = prefs.subagent_folder_mode;
                self.auto_approve_confirmations = prefs.auto_approve_confirmations;
                self.auto_bind_subagents_to_pc = prefs.auto_bind_subagents_to_pc;
                if self.subagent_folder_mode
                    && matches!(
                        self.conv_filter,
                        ConvFilter::AgentsOnly | ConvFilter::ChatsOnly
                    )
                {
                    self.conv_filter = ConvFilter::All;
                }
                if prefs.sidebar_width > 0 {
                    self.sidebar_width =
                        clamp_sidebar_width(prefs.sidebar_width as f32, self.window_width);
                }
                Task::none()
            }
            Message::PreferencesLoaded(Err(_)) => Task::none(),
            Message::PreferencesSaved(Ok(_)) => Task::none(),
            Message::PreferencesSaved(Err(e)) => {
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to save preferences")
                ));
                Task::none()
            }
            Message::UsageLoaded(Ok(mut u)) => {
                self.usage_loading = false;
                u.buckets.sort_by_key(usage_bucket_sort_key);
                self.usage_info = Some(u);
                self.usage_ring_cache.clear();
                Task::none()
            }
            Message::UsageLoaded(Err(_)) => {
                self.usage_loading = false;
                Task::none()
            }
            Message::QuotaLoaded(Ok(q)) => {
                self.quota_info = Some(q);
                Task::none()
            }
            Message::QuotaLoaded(Err(_)) => Task::none(),
            Message::RefreshSkills => {
                self.skills_loading = true;
                Task::perform(ipc::list_skills(true), Message::SkillsLoaded)
            }
            Message::SkillsLoaded(Ok(res)) => {
                self.skills = res.skills;
                self.skills_loading = false;
                self.skills_loaded = true;
                Task::none()
            }
            Message::SkillsLoaded(Err(e)) => {
                self.skills_loading = false;
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to load server skills")
                ));
                Task::none()
            }
            Message::ToggleSkillEnabled(idx) => {
                let Some(sk) = self.skills.get_mut(idx) else {
                    return Task::none();
                };
                if self.toggling_skill_id.as_deref() == Some(sk.skill_id.as_str()) {
                    return Task::none();
                }
                let prev = sk.enabled;
                let next = !prev;
                let skill_id = sk.skill_id.clone();
                sk.enabled = next;
                self.toggling_skill_id = Some(skill_id.clone());
                Task::perform(
                    ipc::set_skill_enabled(skill_id.clone(), next),
                    move |res| Message::SkillToggled(skill_id, prev, res),
                )
            }
            Message::SkillToggled(skill_id, prev, Ok(updated)) => {
                if self.toggling_skill_id.as_deref() == Some(skill_id.as_str()) {
                    self.toggling_skill_id = None;
                }
                let final_enabled = if !updated.skill_id.is_empty() {
                    if let Some(sk) = self.skills.iter_mut().find(|s| s.skill_id == skill_id) {
                        *sk = updated.clone();
                    }
                    updated.enabled
                } else {
                    !prev
                };
                self.show_toast(t(
                    self.locale,
                    if final_enabled {
                        "Skill enabled"
                    } else {
                        "Skill disabled"
                    },
                ));
                Task::none()
            }
            Message::SkillToggled(skill_id, prev, Err(e)) => {
                if self.toggling_skill_id.as_deref() == Some(skill_id.as_str()) {
                    self.toggling_skill_id = None;
                }
                if let Some(sk) = self.skills.iter_mut().find(|s| s.skill_id == skill_id) {
                    sk.enabled = prev;
                }
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Failed to toggle skill")
                ));
                Task::none()
            }
            Message::RefreshAll => {
                self.model_menu_open = false;
                self.thinking_submenu_open = false;
                self.device_menu_open = false;
                self.tools_menu_open = false;
                self.more_menu_open = false;
                self.filter_menu_open = false;
                self.conv_menu_target = None;
                let mut tasks = vec![self.refresh_all_data(false)];
                if self.settings_modal_open || self.skills_loaded {
                    tasks.push(Task::perform(ipc::get_quota(), Message::QuotaLoaded));
                    self.skills_loading = true;
                    tasks.push(Task::perform(ipc::list_skills(true), Message::SkillsLoaded));
                }
                Task::batch(tasks)
            }
            Message::ToggleSidebar => {
                self.sidebar_open = !self.sidebar_open;
                if !self.sidebar_open {
                    self.sidebar_resizing = false;
                    self.sidebar_resize_hovered = false;
                    self.sidebar_resize_start_width = None;
                }
                Task::none()
            }
            Message::StartSidebarResize => {
                if self.sidebar_open {
                    self.sidebar_resizing = true;
                    self.sidebar_resize_start_width = Some(self.sidebar_width);
                }
                Task::none()
            }
            Message::SidebarResizeHover(hovered) => {
                self.sidebar_resize_hovered = hovered;
                Task::none()
            }
            Message::ResetSidebarWidth => {
                self.sidebar_resizing = false;
                self.sidebar_resize_start_width = None;
                let next = clamp_sidebar_width(SIDEBAR_DEFAULT_WIDTH, self.window_width);
                if (self.sidebar_width - next).abs() < 0.5 {
                    return Task::none();
                }
                self.sidebar_width = next;
                Task::perform(
                    ipc::save_preferences(serde_json::json!({ "sidebar_width": next.round() as i32 })),
                    Message::PreferencesSaved,
                )
            }
            Message::SidebarResizeEvent(ev) => match ev {
                Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    if self.sidebar_resizing {
                        let next = clamp_sidebar_width(position.x, self.window_width);
                        if (self.sidebar_width - next).abs() >= 1.0 {
                            self.sidebar_width = next;
                        }
                    }
                    Task::none()
                }
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                | Event::Window(window::Event::Unfocused) => {
                    if !self.sidebar_resizing {
                        return Task::none();
                    }
                    self.sidebar_resizing = false;
                    let start = self.sidebar_resize_start_width.take();
                    if start.is_some_and(|w| (self.sidebar_width - w).abs() < 1.0) {
                        return Task::none();
                    }
                    let saved_w = self.sidebar_width.round() as i32;
                    Task::perform(
                        ipc::save_preferences(serde_json::json!({ "sidebar_width": saved_w })),
                        Message::PreferencesSaved,
                    )
                }
                _ => Task::none(),
            },
            Message::SwitchSection(sec) => {
                self.model_menu_open = false;
                self.thinking_submenu_open = false;
                self.tools_menu_open = false;
                self.more_menu_open = false;
                self.filter_menu_open = false;
                self.settings_menu_open = false;
                self.settings_theme_sub = false;
                self.settings_lang_sub = false;
                self.header_conv_menu_open = false;
                self.conv_menu_target = None;
                self.image_aspect_open = false;
                self.image_style_open = false;
                if sec == ActiveSection::Notebooks {
                    self.notebook_editor_open = false;
                }
                self.active_section = sec.clone();
                match sec {
                    ActiveSection::Library | ActiveSection::Images => {
                        self.library_loading = true;
                        Task::batch([
                            Task::perform(ipc::list_library(), Message::LibraryLoaded),
                            self.preload_library_images(),
                        ])
                    }
                    ActiveSection::Schedules => {
                        self.schedules_loading = true;
                        Task::perform(ipc::list_schedules(), Message::SchedulesLoaded)
                    }
                    ActiveSection::Notebooks => {
                        self.notebooks_loading = true;
                        Task::perform(ipc::list_notebooks(), Message::NotebooksLoaded)
                    }
                    ActiveSection::GemsHub => {
                        self.bots_loading = true;
                        Task::perform(ipc::list_bots(), Message::BotsLoaded)
                    }
                    ActiveSection::UsageLimits => {
                        self.usage_loading = true;
                        Task::batch([
                            Task::perform(ipc::get_usage(), Message::UsageLoaded),
                            Task::perform(ipc::get_quota(), Message::QuotaLoaded),
                        ])
                    }
                    ActiveSection::Personalize => {
                        if !self.skills_loaded && !self.skills_loading {
                            self.skills_loading = true;
                            Task::perform(ipc::list_skills(false), Message::SkillsLoaded)
                        } else {
                            Task::none()
                        }
                    }
                    _ => Task::none(),
                }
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
