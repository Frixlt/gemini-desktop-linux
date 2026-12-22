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
    pub(super) fn update_menus_composer(&mut self, message: Message) -> Result<Task<Message>, Message> {
        let mut unhandled: Option<Message> = None;
        let task = (|| -> Task<Message> {
            match message {
            Message::ToggleMoreMenu => {
                self.more_menu_open = !self.more_menu_open;
                if self.more_menu_open {
                    self.filter_menu_open = false;
                    self.conv_menu_target = None;
                }
                Task::none()
            }
            Message::CloseMoreMenu => {
                self.more_menu_open = false;
                Task::none()
            }
            Message::ToggleFilterMenu => {
                self.filter_menu_open = !self.filter_menu_open;
                if self.filter_menu_open {
                    self.more_menu_open = false;
                    self.conv_menu_target = None;
                }
                Task::none()
            }
            Message::CloseFilterMenu => {
                self.filter_menu_open = false;
                Task::none()
            }
            Message::SetConvFilter(f) => {
                self.conv_filter = f;
                self.filter_menu_open = false;
                Task::none()
            }
            Message::OpenConvMenu(conv_id) => {
                let same = self.conv_menu_target.as_deref() == Some(conv_id.as_str());
                self.conv_menu_target = if same { None } else { Some(conv_id) };
                self.conv_menu_notebook_sub = false;
                self.more_menu_open = false;
                self.filter_menu_open = false;
                Task::none()
            }
            Message::CloseConvMenu => {
                self.conv_menu_target = None;
                self.conv_menu_notebook_sub = false;
                Task::none()
            }
            Message::ToggleConvMenuNotebookSub => {
                self.conv_menu_notebook_sub = !self.conv_menu_notebook_sub;
                Task::none()
            }
            Message::HoverConv(conv_id) => {
                self.hovered_conv_id = Some(conv_id);
                Task::none()
            }
            Message::LeaveConv(conv_id) => {
                if self.hovered_conv_id.as_deref() == Some(conv_id.as_str()) {
                    self.hovered_conv_id = None;
                }
                Task::none()
            }
            Message::SidebarScrolled(y) => {
                self.sidebar_scroll_y = y;
                Task::none()
            }
            Message::ChatScrolled(viewport) => {
                if (self.chat_scroll_abs_y - viewport.abs_y).abs() > 4.0 {
                    self.chat_scroll_abs_y = viewport.abs_y;
                    if self.text_selection_ask.is_some() {
                        self.text_selection_ask = None;
                        selectable_text::clear_selection_snapshot();
                    }
                }
                let next = self.chat_scrolled_up_after(viewport);
                if self.chat_scrolled_up != next {
                    self.chat_scrolled_up = next;
                }
                Task::none()
            }
            Message::ScrollChatToBottom => {
                self.chat_scrolled_up = false;
                Self::scroll_to_bottom()
            }
            Message::OpenSearchModal => {
                self.search_modal_open = true;
                self.canvas_preview = None;
                self.model_menu_open = false;
                self.thinking_submenu_open = false;
                self.tools_menu_open = false;
                self.device_menu_open = false;
                self.more_menu_open = false;
                self.filter_menu_open = false;
                self.conv_menu_target = None;
                self.conv_menu_notebook_sub = false;
                self.settings_modal_open = false;
                operation::focus(SEARCH_INPUT_ID)
            }
            Message::CloseSearchModal => {
                self.search_modal_open = false;
                Task::none()
            }
            Message::SearchQueryChanged(q) => {
                self.search_query = q;
                self.search_seq = self.search_seq.wrapping_add(1);
                self.search_loading = false;
                if self.search_query.trim().is_empty() {
                    self.search_hits.clear();
                }
                Task::none()
            }
            Message::SubmitServerSearch => {
                let q = self.search_query.trim().to_string();
                self.search_seq = self.search_seq.wrapping_add(1);
                if q.is_empty() {
                    self.search_hits.clear();
                    self.search_loading = false;
                    return Task::none();
                }
                let seq = self.search_seq;
                self.search_loading = true;
                Task::perform(ipc::search_conversations(q), move |res| {
                    Message::ServerSearchLoaded(seq, res)
                })
            }
            Message::ServerSearchLoaded(seq, Ok(res)) => {
                if seq != self.search_seq {
                    return Task::none();
                }
                self.search_loading = false;
                self.search_hits = res.hits;
                Task::none()
            }
            Message::ServerSearchLoaded(seq, Err(e)) => {
                if seq != self.search_seq {
                    return Task::none();
                }
                self.search_loading = false;
                self.error_banner = Some(format!(
                    "{}: {e}",
                    t(self.locale, "Conversation search failed")
                ));
                Task::none()
            }
            Message::OpenSettingsModal => {
                self.settings_modal_open = true;
                self.settings_menu_open = false;
                self.settings_theme_sub = false;
                self.settings_lang_sub = false;
                self.header_conv_menu_open = false;
                self.search_modal_open = false;
                self.canvas_preview = None;
                self.model_menu_open = false;
                self.thinking_submenu_open = false;
                self.tools_menu_open = false;
                self.screenshot_menu_open = false;
                self.device_menu_open = false;
                self.more_menu_open = false;
                self.filter_menu_open = false;
                self.conv_menu_target = None;
                self.conv_menu_notebook_sub = false;
                self.usage_loading = true;
                let mut tasks = vec![
                    Task::perform(ipc::list_accounts(), Message::AccountsLoaded),
                    Task::perform(ipc::get_proxy(), Message::ProxyLoaded),
                    Task::perform(ipc::get_browser_settings(), Message::BrowserSettingsLoaded),
                    Task::perform(ipc::get_browser_settings(), Message::BrowserSettingsLoaded),
                    Task::perform(ipc::list_devices(), Message::DevicesLoaded),
                    Task::perform(ipc::get_remote_status(), Message::RemoteStatusLoaded),
                    Task::perform(ipc::get_usage(), Message::UsageLoaded),
                    Task::perform(ipc::get_quota(), Message::QuotaLoaded),
                ];
                if !self.skills_loaded && !self.skills_loading {
                    self.skills_loading = true;
                    tasks.push(Task::perform(ipc::list_skills(false), Message::SkillsLoaded));
                }
                if !self.imports_loaded && !self.imports_loading {
                    self.imports_loading = true;
                    tasks.push(Task::perform(ipc::list_imports(false), Message::ImportsLoaded));
                }
                Task::batch(tasks)
            }
            Message::CloseSettingsModal => {
                self.settings_modal_open = false;
                Task::none()
            }
            Message::ToggleSettingsMenu => {
                self.settings_menu_open = !self.settings_menu_open;
                self.settings_theme_sub = false;
                self.settings_lang_sub = false;
                if self.settings_menu_open {
                    self.more_menu_open = false;
                    self.filter_menu_open = false;
                    self.conv_menu_target = None;
                    self.header_conv_menu_open = false;
                    self.model_menu_open = false;
                    self.tools_menu_open = false;
                    self.screenshot_menu_open = false;
                    self.device_menu_open = false;
                    return Task::perform(ipc::list_accounts(), Message::AccountsLoaded);
                }
                Task::none()
            }
            Message::CloseSettingsMenu => {
                self.settings_menu_open = false;
                self.settings_theme_sub = false;
                self.settings_lang_sub = false;
                Task::none()
            }
            Message::ToggleSettingsThemeSub => {
                self.settings_theme_sub = !self.settings_theme_sub;
                if self.settings_theme_sub {
                    self.settings_lang_sub = false;
                }
                Task::none()
            }
            Message::ToggleSettingsLangSub => {
                self.settings_lang_sub = !self.settings_lang_sub;
                if self.settings_lang_sub {
                    self.settings_theme_sub = false;
                }
                Task::none()
            }
            Message::ToggleHeaderConvMenu => {
                self.header_conv_menu_open = !self.header_conv_menu_open;
                if self.header_conv_menu_open {
                    self.settings_menu_open = false;
                    self.more_menu_open = false;
                    self.filter_menu_open = false;
                    self.conv_menu_target = None;
                    self.model_menu_open = false;
                    self.tools_menu_open = false;
                    self.device_menu_open = false;
                }
                Task::none()
            }
            Message::CloseHeaderConvMenu => {
                self.header_conv_menu_open = false;
                Task::none()
            }
            Message::OpenGemsFromSettings => {
                self.settings_modal_open = false;
                self.settings_menu_open = false;
                self.update_inner(Message::SwitchSection(ActiveSection::GemsHub))
            }
            Message::SetPersonalizeTab(tab) => {
                self.personalize_tab = tab;
                if self.personalize_tab == "skills" && !self.skills_loaded && !self.skills_loading {
                    self.skills_loading = true;
                    Task::perform(ipc::list_skills(false), Message::SkillsLoaded)
                } else {
                    Task::none()
                }
            }
            Message::PersonalizeSearchChanged(q) => {
                self.personalize_search = q;
                Task::none()
            }
            Message::SetThemeMode(mode) => {
                self.theme_mode = mode;
                let next = AppTheme::load_with_mode(mode, self.system_dark_fallback);
                self.set_palette(next);
                let lbl = mode.label_for(self.locale);
                self.show_toast(format!("{}: {lbl}", t(self.locale, "Theme")));
                Task::perform(
                    ipc::save_preferences(serde_json::json!({ "theme_mode": mode.as_str() })),
                    Message::PreferencesSaved,
                )
            }
            Message::SetLanguagePref(pref) => {
                self.language_pref = pref;
                self.locale = pref.resolve();
                let lbl = pref.label(self.locale);
                self.show_toast(format!("{}: {lbl}", t(self.locale, "Language")));
                Task::perform(
                    ipc::save_preferences(serde_json::json!({ "language": pref.as_str() })),
                    Message::PreferencesSaved,
                )
            }
            Message::TogglePersonalIntelligence => {
                self.personal_intelligence = !self.personal_intelligence;
                let enabled = self.personal_intelligence;
                self.show_toast(t(
                    self.locale,
                    if enabled {
                        "Personal Intelligence enabled"
                    } else {
                        "Personal Intelligence disabled"
                    },
                ));
                Task::perform(
                    ipc::save_preferences(serde_json::json!({ "personal_intelligence": enabled })),
                    Message::PreferencesSaved,
                )
            }
            Message::CustomInstructionsChanged(val) => {
                self.custom_instructions_draft = val;
                Task::none()
            }
            Message::SaveCustomInstructions => {
                let text = self.custom_instructions_draft.trim().to_string();
                self.show_toast(t(self.locale, "Custom instructions saved"));
                Task::perform(
                    ipc::save_preferences(serde_json::json!({ "custom_instructions": text })),
                    Message::PreferencesSaved,
                )
            }
            Message::ToggleModelMenu => {
                self.model_menu_open = !self.model_menu_open;
                self.thinking_submenu_open = false;
                if self.model_menu_open {
                    self.device_menu_open = false;
                    self.tools_menu_open = false;
                }
                Task::none()
            }
            Message::CloseModelMenu => {
                self.model_menu_open = false;
                self.thinking_submenu_open = false;
                Task::none()
            }
            Message::SelectModel(id) => {
                self.selected_model_id = Some(id.clone());
                self.model_menu_open = false;
                self.thinking_submenu_open = false;
                Task::perform(
                    ipc::save_preferences(serde_json::json!({ "selected_model_id": id })),
                    Message::PreferencesSaved,
                )
            }
            Message::ToggleThinkingSubmenu => {
                self.thinking_submenu_open = !self.thinking_submenu_open;
                Task::none()
            }
            Message::SelectThinkingLevel(lv) => {
                self.thinking_level = lv;
                self.thinking_submenu_open = false;
                self.model_menu_open = false;
                let label = t(
                    self.locale,
                    match lv {
                        THINKING_LOW => "Low",
                        THINKING_HIGH => "High",
                        _ => "Medium",
                    },
                );
                self.show_toast(format!("{}: {label}", t(self.locale, "Thinking level")));
                Task::perform(
                    ipc::save_preferences(serde_json::json!({ "thinking_level": lv })),
                    Message::PreferencesSaved,
                )
            }
            Message::ToggleToolsMenu => {
                self.tools_menu_open = !self.tools_menu_open;
                if self.tools_menu_open {
                    self.model_menu_open = false;
                    self.thinking_submenu_open = false;
                    self.device_menu_open = false;
                }
                Task::none()
            }
            Message::CloseToolsMenu => {
                self.tools_menu_open = false;
                Task::none()
            }
            Message::SelectFeatureMode(mode) => {
                self.selected_feature_mode = if self.selected_feature_mode == mode {
                    0
                } else {
                    mode
                };
                self.tools_menu_open = false;
                if let Some(lbl) = feature_mode_label(self.selected_feature_mode) {
                    let loc_lbl = t(self.locale, lbl);
                    self.show_toast(format!(
                        "{}: {loc_lbl}",
                        t(self.locale, "Tool enabled")
                    ));
                }
                Task::none()
            }
            Message::ClearFeatureMode => {
                self.selected_feature_mode = 0;
                Task::none()
            }
            Message::InsertMention(name) => {
                let current = self.composer.text();
                let replaced =
                    replace_mention_token(&current, &name, self.mention_query.as_deref());
                self.composer = text_editor::Content::with_text(&replaced);
                // Keep cursor at end so typing continues after the inserted mention.
                self.composer
                    .perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
                self.composer_has_text = !replaced.trim().is_empty();
                self.mention_query = None;
                if name == computer_use::MENTION && !self.remote_status.computer_use.enabled {
                    return self.update_computer_use(computer_use::Msg::Pick);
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
