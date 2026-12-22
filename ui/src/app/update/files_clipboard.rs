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
    pub(super) fn update_files_clipboard(&mut self, message: Message) -> Result<Task<Message>, Message> {
        let mut unhandled: Option<Message> = None;
        let task = (|| -> Task<Message> {
            match message {
            Message::ModelFileActionDone(Ok(msg)) => {
                self.show_toast(msg);
                Task::none()
            }
            Message::ModelFileActionDone(Err(e)) => {
                self.error_banner = Some(e);
                Task::none()
            }
            Message::RefreshAccounts => {
                Task::perform(ipc::list_accounts(), Message::AccountsLoaded)
            }
            Message::AccountsLoaded(Ok(res)) => {
                self.accounts = res.accounts;
                Task::none()
            }
            Message::AccountsLoaded(Err(_)) => Task::none(),
            Message::SwitchAccount(profile) => {
                if self.account_action_busy {
                    return Task::none();
                }
                self.account_action_busy = true;
                self.settings_menu_open = false;
                let prof_clone = profile.clone();
                Task::perform(ipc::ensure_account_daemon(profile), move |res| {
                    Message::AccountEnsuredForSwitch(prof_clone, res)
                })
            }
            Message::AccountEnsuredForSwitch(profile, Ok(_info)) => {
                self.account_action_busy = false;
                let norm = ipc::normalize_profile(&profile).unwrap_or(None);
                ipc::set_profile(norm.clone());
                self.active_profile = norm;
                self.cancel_active_stream();
                for (_, bg) in self.bg_streams.drain() {
                    bg.handle.abort();
                    for path in bg.temp_files {
                        capture::remove_managed_media_file(&path);
                    }
                }
                self.reset_chat_state(true);
                self.settings_modal_open = false;
                self.settings_menu_open = false;
                self.image_preview = None;
                self.canvas_preview = None;
                self.text_selection_ask = None;
                selectable_text::clear_selection_snapshot();
                self.profile = UserProfile::default();
                self.avatar_handle = None;
                self.devices.clear();
                self.cached_remote_devices.clear();
                self.selected_device_id = None;
                self.remote_status = RemoteStatusSnapshot::default();
                self.remote_in_progress_convs.clear();
                self.pending_final_sync = None;
                self.expanded_tool_cards.clear();
                self.expanded_confirmation_msgs.clear();
                self.last_cleared_confirmation = None;
                self.auto_approved_response_ids.clear();
                self.known_subagent_ids.clear();
                self.subagent_ids_seeded = false;
                self.expanded_subagent_folders.clear();
                self.expanded_subagent_show_all.clear();
                self.live_stream_connected = false;
                self.conversations.clear();
                self.conversations_loading = true;
                self.conversations_next_page_token = None;
                self.monothread_conv_id = None;
                self.agent_runs.clear();
                for old in std::mem::take(&mut self.attached_files) {
                    capture::remove_managed_media_file(&old);
                }
                self.attached_file_sizes.clear();
                self.attached_image_thumbs.clear();
                self.models.clear();
                self.models_loading = true;
                self.bots.clear();
                self.notebooks.clear();
                self.schedules.clear();
                self.library_items.clear();
                self.show_toast(format!("{}: {profile}", t(self.locale, "Switch account")));
                let mut tasks = vec![
                    Task::perform(ipc::health(), Message::HealthLoaded),
                    Task::perform(ipc::get_profile(), Message::ProfileLoaded),
                    Task::perform(ipc::get_avatar_bytes(), Message::AvatarLoaded),
                    Task::perform(ipc::list_accounts(), Message::AccountsLoaded),
                    Task::perform(ipc::get_proxy(), Message::ProxyLoaded),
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
                if let Some((cid, title)) = self.pending_open_conv.take() {
                    tasks.push(self.update_inner(Message::SelectConversation(cid, title)));
                }
                Task::batch(tasks)
            }
            Message::AccountEnsuredForSwitch(_profile, Err(e)) => {
                self.account_action_busy = false;
                self.pending_open_conv = None;
                self.error_banner = Some(e);
                Task::none()
            }
            Message::OpenAccountWindow(profile) => {
                if self.account_action_busy {
                    return Task::none();
                }
                self.account_action_busy = true;
                self.settings_menu_open = false;
                let prof_clone = profile.clone();
                Task::perform(ipc::ensure_account_daemon(profile), move |res| {
                    Message::AccountEnsuredForWindow(prof_clone, res)
                })
            }
            Message::AccountEnsuredForWindow(profile, Ok(_info)) => {
                self.account_action_busy = false;
                if let Err(e) = ipc::spawn_ui_window_for_profile(&profile) {
                    self.error_banner = Some(e);
                } else {
                    self.show_toast(format!("{}: {profile}", t(self.locale, "Open in new window")));
                }
                Task::perform(ipc::list_accounts(), Message::AccountsLoaded)
            }
            Message::AccountEnsuredForWindow(_profile, Err(e)) => {
                self.account_action_busy = false;
                self.error_banner = Some(e);
                Task::none()
            }
            Message::OpenNewWindow => {
                match ipc::spawn_new_window_current_profile(None) {
                    Ok(()) => {
                        self.show_toast(t(self.locale, "Open in new window"));
                    }
                    Err(e) => self.error_banner = Some(e),
                }
                Task::none()
            }
            Message::OpenConversationInNewWindow(cid) => {
                self.conv_menu_target = None;
                self.conv_menu_notebook_sub = false;
                self.header_conv_menu_open = false;
                match ipc::spawn_new_window_current_profile(Some(&cid)) {
                    Ok(()) => {
                        self.show_toast(t(self.locale, "Open in new window"));
                    }
                    Err(e) => self.error_banner = Some(e),
                }
                Task::none()
            }
            Message::NewAccountProfileChanged(v) => {
                self.new_account_profile_draft = v;
                Task::none()
            }
            Message::AddAndLoginAccount => {
                let raw = self.new_account_profile_draft.trim().to_string();
                let target = if raw.is_empty() {
                    let mut n = 2usize;
                    while self.accounts.iter().any(|a| a.profile == n.to_string()) {
                        n += 1;
                    }
                    n.to_string()
                } else {
                    raw
                };
                self.new_account_profile_draft.clear();
                self.update_inner(Message::LoginAccount(target))
            }
            Message::LoginAccount(profile) => {
                if self.account_action_busy {
                    return Task::none();
                }
                self.account_action_busy = true;
                let prof_clone = profile.clone();
                self.show_toast(format!("{}: {profile}", t(self.locale, "Sign in")));
                Task::perform(ipc::login_account(profile), move |res| {
                    Message::AccountLoginFinished(prof_clone, res)
                })
            }
            Message::AccountLoginFinished(profile, Ok(_info)) => {
                self.account_action_busy = false;
                self.show_toast(format!("{}: {profile}", t(self.locale, "Sign in")));
                Task::perform(ipc::list_accounts(), Message::AccountsLoaded)
            }
            Message::AccountLoginFinished(_profile, Err(e)) => {
                self.account_action_busy = false;
                self.error_banner = Some(e);
                Task::perform(ipc::list_accounts(), Message::AccountsLoaded)
            }
            Message::ProxyLoaded(Ok(cfg)) => {
                self.proxy_enabled = cfg.enabled;
                self.proxy_url_draft = cfg.url;
                self.proxy_no_proxy_draft = cfg.no_proxy;
                self.proxy_env_hint = cfg.env_proxy;
                Task::none()
            }
            Message::ProxyLoaded(Err(_)) => Task::none(),
            Message::ToggleProxyEnabled => {
                self.proxy_enabled = !self.proxy_enabled;
                self.proxy_test_status = None;
                Task::none()
            }
            Message::ProxyUrlChanged(v) => {
                self.proxy_url_draft = v;
                self.proxy_test_status = None;
                Task::none()
            }
            Message::ProxyNoProxyChanged(v) => {
                self.proxy_no_proxy_draft = v;
                Task::none()
            }
            Message::SetProxyScheme(scheme) => {
                let trimmed = self.proxy_url_draft.trim();
                let rest = if let Some((_, after)) = trimmed.split_once("://") {
                    after
                } else if trimmed.is_empty() {
                    if scheme.starts_with("socks") {
                        "127.0.0.1:1080"
                    } else {
                        "127.0.0.1:8080"
                    }
                } else {
                    trimmed
                };
                self.proxy_url_draft = format!("{scheme}://{rest}");
                self.proxy_enabled = true;
                self.proxy_test_status = None;
                Task::none()
            }
            Message::SaveProxyConfig => {
                if self.proxy_saving {
                    return Task::none();
                }
                self.proxy_saving = true;
                self.proxy_test_status = None;
                Task::perform(
                    ipc::patch_proxy(
                        self.proxy_enabled,
                        self.proxy_url_draft.trim().to_string(),
                        self.proxy_no_proxy_draft.trim().to_string(),
                    ),
                    Message::ProxySaved,
                )
            }
            Message::ProxySaved(Ok(cfg)) => {
                self.proxy_saving = false;
                self.proxy_enabled = cfg.enabled;
                self.proxy_url_draft = cfg.url;
                self.proxy_no_proxy_draft = cfg.no_proxy;
                self.proxy_env_hint = cfg.env_proxy;
                self.show_toast(t(self.locale, "Proxy settings saved"));
                Task::none()
            }
            Message::ProxySaved(Err(e)) => {
                self.proxy_saving = false;
                self.proxy_test_status = Some((false, e.clone()));
                self.error_banner = Some(e);
                Task::none()
            }
            Message::TestProxyConfig => {
                if self.proxy_testing {
                    return Task::none();
                }
                self.proxy_testing = true;
                self.proxy_test_status = None;
                Task::perform(
                    ipc::test_proxy(
                        self.proxy_enabled,
                        self.proxy_url_draft.trim().to_string(),
                        self.proxy_no_proxy_draft.trim().to_string(),
                    ),
                    Message::ProxyTested,
                )
            }
            Message::ProxyTested(Ok(res)) => {
                self.proxy_testing = false;
                if res.ok {
                    self.proxy_test_status = Some((
                        true,
                        format!("OK · HTTP {} ({} ms)", res.status_code, res.latency_ms),
                    ));
                } else {
                    self.proxy_test_status = Some((false, res.error));
                }
                Task::none()
            }
            Message::ProxyTested(Err(e)) => {
                self.proxy_testing = false;
                self.proxy_test_status = Some((false, e));
                Task::none()
            }
            Message::PasteFromClipboard { fallback_to_editor } => {
                if !fallback_to_editor && !self.can_paste_clipboard_image_globally() {
                    return Task::none();
                }
                Task::perform(capture::read_clipboard_media(), move |result| {
                    Message::ClipboardMediaRead {
                        result,
                        fallback_to_editor,
                    }
                })
            }
            Message::PastePlainTextFromClipboard => {
                clipboard::read().map(Message::ClipboardPlainTextPasted)
            }
            Message::ClipboardMediaRead {
                result,
                fallback_to_editor,
            } => match result {
                Ok(paths) if !paths.is_empty() => {
                    let mut added = 0usize;
                    for path in paths {
                        if self.stage_attached_file(path) {
                            added += 1;
                        }
                    }
                    if added == 1 {
                        self.show_toast(t(self.locale, "Clipboard image attached"));
                    } else if added > 1 {
                        self.show_toast(match self.locale {
                            Locale::Ko => crate::i18n::ko_fmt1("files_attached", &added.to_string()),
                            Locale::En => format!("Attached {added} files"),
                            Locale::Ja => format!("ファイルを {added}件 添付しました"),
                            Locale::Zh => format!("已附加 {added} 个文件"),
                            Locale::Ru => format!("Прикреплено файлов: {added}"),
                        });
                    }
                    Task::none()
                }
                Ok(_) => {
                    if fallback_to_editor {
                        clipboard::read().map(Message::ClipboardTextPasted)
                    } else {
                        clipboard::read().map(Message::ClipboardPathOnlyRead)
                    }
                }
                Err(e) => {
                    if fallback_to_editor {
                        self.show_toast(e);
                        clipboard::read().map(Message::ClipboardTextPasted)
                    } else {
                        self.error_banner = Some(e);
                        Task::none()
                    }
                }
            },
            Message::ClipboardImageRead {
                result,
                fallback_to_editor,
            } => match result {
                Ok(Some(path)) => {
                    self.stage_attached_file(path);
                    self.show_toast(t(self.locale, "Clipboard image attached"));
                    Task::none()
                }
                Ok(None) => {
                    if fallback_to_editor {
                        clipboard::read().map(Message::ClipboardTextPasted)
                    } else {
                        self.show_toast(t(self.locale, "No image in clipboard"));
                        Task::none()
                    }
                }
                Err(e) => {
                    if fallback_to_editor {
                        self.show_toast(e);
                        clipboard::read().map(Message::ClipboardTextPasted)
                    } else {
                        self.error_banner = Some(e);
                        Task::none()
                    }
                }
            },
            Message::ClipboardTextPasted(Some(text)) => {
                if !text.is_empty() {
                    let file_paths = extract_pasted_local_file_paths(&text);
                    if !file_paths.is_empty() {
                        let mut added = 0usize;
                        for path in file_paths {
                            if self.stage_attached_file(path) {
                                added += 1;
                            }
                        }
                        if added == 1 {
                            self.show_toast(match self.locale {
                                Locale::Ko => crate::i18n::t(Locale::Ko, "File attached").to_string(),
                                Locale::En => "Attached file".to_string(),
                                Locale::Ja => "ファイルを添付しました".to_string(),
                                Locale::Zh => "已附加文件".to_string(),
                                Locale::Ru => "Файл прикреплён".to_string(),
                            });
                        } else if added > 1 {
                            self.show_toast(match self.locale {
                                Locale::Ko => crate::i18n::ko_fmt1("files_attached", &added.to_string()),
                                Locale::En => format!("Attached {added} files"),
                                Locale::Ja => format!("ファイルを {added}件 添付しました"),
                                Locale::Zh => format!("已附加 {added} 个文件"),
                                Locale::Ru => format!("Прикреплено файлов: {added}"),
                            });
                        }
                        return Task::none();
                    }
                    self.composer.perform(text_editor::Action::Edit(
                        text_editor::Edit::Paste(std::sync::Arc::new(text)),
                    ));
                    let current = self.composer.text();
                    self.composer_has_text = !current.trim().is_empty();
                    self.mention_query = extract_mention_query(&current);
                }
                Task::none()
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
