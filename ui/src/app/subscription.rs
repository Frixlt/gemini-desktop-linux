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
    pub(crate) fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            system::theme_changes().map(Message::SystemThemeChanged),
            window::close_requests().map(Message::WindowCloseRequested),
            window::close_events().map(Message::WindowClosed),
            if self.secondary_window {
                Subscription::none()
            } else {
                Subscription::run(tray::run_tray_service).map(Message::TrayEventReceived)
            },
            event::listen_with(|ev, status, _id| {
                if status == event::Status::Ignored
                    && let Event::Keyboard(keyboard::Event::KeyPressed {
                        key,
                        physical_key,
                        modifiers,
                        ..
                    }) = &ev
                    && modifiers.command()
                    && !modifiers.alt()
                    && !modifiers.shift()
                    && key.to_latin(*physical_key) == Some('v')
                {
                    return Some(Message::PasteFromClipboard {
                        fallback_to_editor: false,
                    });
                }
                let interested = match &ev {
                    Event::Window(
                        window::Event::FileHovered(_)
                        | window::Event::FilesHoveredLeft
                        | window::Event::FileDropped(_)
                        | window::Event::Unfocused
                        | window::Event::Resized(_),
                    ) => true,
                    Event::Keyboard(keyboard::Event::KeyPressed {
                        key, modifiers, ..
                    }) => {
                        if modifiers.control() {
                            matches!(
                                key,
                                keyboard::Key::Character(ch)
                                    if matches!(ch.as_str(), "n" | "N" | "o" | "O" | "b" | "B" | "k" | "K" | "q" | "Q" | "r" | "R" | "," | "6" | "^")
                            )
                        } else {
                            matches!(
                                key,
                                keyboard::Key::Named(
                                    keyboard::key::Named::Escape | keyboard::key::Named::F5
                                )
                            )
                        }
                    }
                    Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => true,
                    _ => false,
                };
                if interested {
                    Some(Message::RuntimeEvent(ev))
                } else {
                    None
                }
            }),
            ipc::stream_remote_events_subscription(self.active_profile.clone())
                .map(Message::RemoteEventReceived),
        ];

        // Subscribe to cursor move/release only while dragging the sidebar or inspector divider to keep idle redraws at zero.
        if self.sidebar_resizing {
            subs.push(event::listen_with(|ev, _status, _id| {
                let interested = matches!(
                    ev,
                    Event::Mouse(
                        mouse::Event::CursorMoved { .. }
                            | mouse::Event::ButtonReleased(mouse::Button::Left)
                    ) | Event::Window(window::Event::Unfocused)
                );
                if interested {
                    Some(Message::SidebarResizeEvent(ev))
                } else {
                    None
                }
            }));
        }
        if self.inspector_resizing {
            subs.push(event::listen_with(|ev, _status, _id| {
                let interested = matches!(
                    ev,
                    Event::Mouse(
                        mouse::Event::CursorMoved { .. }
                            | mouse::Event::ButtonReleased(mouse::Button::Left)
                    ) | Event::Window(window::Event::Unfocused)
                );
                if interested {
                    Some(Message::InspectorResizeEvent(ev))
                } else {
                    None
                }
            }));
        }

        // Run only while throttled streaming markdown is pending. If chunks keep arriving, the next chunk parses
        // first and drops this subscription; if the stream pauses (e.g. waiting for a tool), it flushes the tail.
        if self.is_streaming && self.stream_markdown_dirty {
            subs.push(time::every(STREAM_REPARSE_INTERVAL).map(|_| Message::StreamReparseDue));
        }

        // Run the 1s timer while recording, showing a toast, or while the active conversation
        // is streaming / running background work / open in the inspector so the live work
        // stopwatch ticks every second while keeping idle redraws at zero.
        let active_work_tick = self.main_window.is_some()
            && (self.is_streaming
                || self.has_bg_stream_for_active_conv()
                || self.has_running_bg_tasks_for_active_conv()
                || self.inspector.open
                || self.swarm.open);
        if self.voice_recorder.is_some() || self.toast.is_some() || active_work_tick {
            subs.push(time::every(Duration::from_secs(1)).map(|_| Message::Tick));
        }

        // Smooth 30 FPS bee-hive & timeline animation ONLY while the Swarm panel is visible
        // on a visual tab (Hive or Overview) so idle CPU/GPU redraws stay at zero when closed.
        if !cfg!(test)
            && self.main_window.is_some()
            && self.swarm.open
            && matches!(
                self.swarm.active_tab,
                crate::swarm_panel::SwarmTab::Hive | crate::swarm_panel::SwarmTab::Overview
            )
        {
            subs.push(time::every(Duration::from_millis(33)).map(|_| Message::SwarmAnimTick));
        }

        // Run the low-frequency (700ms) pulse timer only when the window is visible and a conversation is active or settling.
        if self.main_window.is_some()
            && (self.has_any_in_progress_conversation() || self.has_active_pending_final_sync())
        {
            subs.push(time::every(Duration::from_millis(700)).map(|_| Message::PulseTick));
        }

        // Poll Omarchy theme changes every 3s only when the window is visible in System theme mode.
        // Keep periodic wakeups at zero while hidden in the tray, and sync immediately once when reopened.
        if self.main_window.is_some() && self.theme_mode == ThemeMode::System {
            subs.push(Subscription::run(watch_omarchy_theme).map(Message::OmarchyThemeChanged));
        }

        // Enable frame subscriptions only while a loading widget (skeleton, mini spinner, progress bar) is visible.
        if !cfg!(test) && self.is_loading_visible() {
            subs.push(window::frames().map(Message::LoadingFrame));
        }

        Subscription::batch(subs)
    }

    pub(crate) fn has_visible_chat_inflight_image(&self) -> bool {
        if self.inflight_image_keys.is_empty() {
            return false;
        }
        self.messages.iter().any(|msg| {
            msg.generated_images.iter().any(|img| {
                let key = markdown_view::generated_image_cache_key(&img.url);
                self.inflight_image_keys.contains(&key)
            })
        })
    }

    pub(crate) fn has_visible_library_inflight_image(&self) -> bool {
        if self.inflight_image_keys.is_empty()
            || !matches!(self.library_filter.as_str(), "all" | "image")
        {
            return false;
        }
        self.library_items.iter().any(|it| {
            matches!(it.kind.as_str(), "image" | "video" | "audio")
                && self.inflight_image_keys.contains(&it.id)
        })
    }

    pub(crate) fn has_visible_images_inflight_image(&self) -> bool {
        if self.inflight_image_keys.is_empty() {
            return false;
        }
        self.library_items
            .iter()
            .filter(|it| it.kind == "image")
            .take(8)
            .any(|it| self.inflight_image_keys.contains(&it.id))
    }

    pub(crate) fn is_streaming_waiting_indicator_visible(&self) -> bool {
        if !self.is_streaming {
            return false;
        }
        let Some(last) = self.messages.last() else {
            return false;
        };
        if last.role != Role::Model {
            return false;
        }
        let has_body = !last.raw_text.is_empty()
            || !last.generated_images.is_empty()
            || !last.artifacts.is_empty()
            || last.follow_up.is_some()
            || last.elicitations.is_some();
        !has_body || (!last.thoughts.is_empty() && !last.thoughts_expanded && last.raw_text.is_empty())
    }

    /// Returns true if the active main section is loading in a way that warrants the top 2px progress line.
    pub(crate) fn is_main_content_loading(&self) -> bool {
        match &self.active_section {
            ActiveSection::Chat => self.loading_history || self.manual_refresh_in_flight,
            ActiveSection::Library => self.library_loading && self.library_items.is_empty(),
            ActiveSection::Schedules => {
                self.schedules_loading
                    && (self.schedules.is_empty() || self.recommended_schedules.is_empty())
            }
            ActiveSection::Notebooks => self.notebooks_loading && self.notebooks.is_empty(),
            ActiveSection::GemsHub => self.bots_loading && self.bots.is_empty(),
            ActiveSection::Gem(bot_id) => self.find_bot(bot_id).is_none() && self.bots_loading,
            ActiveSection::UsageLimits => self.usage_loading && self.usage_info.is_none(),
            ActiveSection::Personalize => {
                self.personalize_tab == "skills" && self.skills_loading
            }
            ActiveSection::Images | ActiveSection::Student | ActiveSection::Videos => false,
        }
    }

    /// Returns true if any loading UI (skeleton, mini spinner, progress bar) is currently visible.
    /// Immediately returns false when hidden in the tray or once all loads finish or error.
    pub(crate) fn is_loading_visible(&self) -> bool {
        if self.main_window.is_none() {
            return false;
        }
        if self.sidebar_open {
            if self.daemon_connecting {
                return true;
            }
            if self.conversations_loading && self.conversations.is_empty() {
                return true;
            }
            if self.loading_more_conversations
                && self.conversations_next_page_token.is_some()
                && !self.conversations.is_empty()
            {
                return true;
            }
        }
        if self.search_modal_open && self.search_loading {
            return true;
        }
        if self.settings_modal_open
            && ((self.usage_loading && self.usage_info.is_none())
                || self.skills_loading
                || self.remote_busy)
        {
            return true;
        }
        if self.model_menu_open && self.models_loading && self.picker_models().is_empty() {
            return true;
        }
        if self.is_main_content_loading() {
            return true;
        }
        match &self.active_section {
            ActiveSection::Chat => {
                self.screen_capturing
                    || self.branching_msg_idx.is_some()
                    || self.is_streaming_waiting_indicator_visible()
                    || self.has_visible_chat_inflight_image()
            }
            ActiveSection::Library => self.has_visible_library_inflight_image(),
            ActiveSection::Images => self.has_visible_images_inflight_image(),
            ActiveSection::Schedules => self.running_schedule_id.is_some(),
            _ => false,
        }
    }

    pub(crate) fn scroll_to_bottom() -> Task<Message> {
        operation::snap_to(CHAT_SCROLL_ID, operation::RelativeOffset::END)
    }

    /// Evaluates scroll updates to decide whether the user left the bottom (show ↓ button, pause auto-follow).
    ///
    /// Uses relative position normally. During streaming, growing text lowers relative position on its own,
    /// so treat it as scrolled up only when the absolute offset moves up; resume following at the bottom.
    pub(crate) fn chat_scrolled_up_after(&mut self, vp: ChatViewport) -> bool {
        const FOLLOW_BREAK_PX: f32 = 8.0;
        // Wheel, touchpad, and drag scrolls arrive in steps. A single jump from far below straight to 0 while following
        // means scroll state was reset, not a user scroll up; the next chunk snaps back to the bottom.
        const RESET_JUMP_MIN_PX: f32 = 200.0;
        let at_bottom = vp.gap <= FOLLOW_BREAK_PX;
        let reset_jump = !self.chat_scrolled_up
            && vp.abs_y <= 0.5
            && self.chat_follow_anchor_y > RESET_JUMP_MIN_PX;
        let moved_up = !at_bottom
            && !reset_jump
            && vp.abs_y < self.chat_follow_anchor_y - FOLLOW_BREAK_PX;
        if at_bottom || vp.abs_y > self.chat_follow_anchor_y {
            self.chat_follow_anchor_y = vp.abs_y;
        }
        if !self.is_streaming {
            return vp.overflow && vp.rel_y < 0.96;
        }
        !at_bottom && (self.chat_scrolled_up || moved_up)
    }

    pub(crate) fn has_any_overlay_open(&self) -> bool {
        self.tos_modal_open
            || self.image_preview.is_some()
            || self.debug_info_msg_idx.is_some()
            || self.canvas_preview.is_some()
            || self.search_modal_open
            || self.settings_modal_open
            || self.settings_menu_open
            || self.header_conv_menu_open
            || self.more_menu_open
            || self.filter_menu_open
            || self.conv_menu_target.is_some()
    }

    pub(crate) fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), 3));
    }

}

pub(crate) fn watch_omarchy_theme() -> impl iced::futures::Stream<Item = String> {
    iced::stream::channel(
        4,
        |mut tx: iced::futures::channel::mpsc::Sender<String>| async move {
            let mut last = AppTheme::current_omarchy_generation();
            loop {
                tokio::time::sleep(Duration::from_secs(3)).await;
                let cur = AppTheme::current_omarchy_generation();
                if cur != last {
                    last = cur.clone();
                    if let Some(generation) = cur
                        && let Err(err) = tx.try_send(generation)
                        && err.is_disconnected()
                    {
                        break;
                    }
                }
            }
        },
    )
}

