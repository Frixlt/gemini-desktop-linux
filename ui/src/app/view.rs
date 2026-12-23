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
    pub(crate) fn view(&self, _window: window::Id) -> Element<'_, Message> {
        // Always keep sidebar_slot (child 0), view_main (child 1), and the top Stack's base (child 0) fixed
        // so toggling the sidebar, modals, or menus never resets the CHAT_SCROLL_ID offset.
        let sidebar_slot: Element<'_, Message> = if self.sidebar_open {
            let border_subtle = self.palette.border_subtle;
            let accent = self.palette.accent;
            let bg_sidebar = self.palette.bg_sidebar;
            let bg_canvas = self.palette.bg_canvas;
            let active_line = self.sidebar_resizing || self.sidebar_resize_hovered;
            let line_color = if active_line { accent } else { border_subtle };
            let line_width = if active_line { 2.0 } else { 1.0 };
            let right_pad = if active_line { 2.0 } else { 3.0 };

            // Renders as a 1px divider at rest with a 6px hit target for dragging to resize the sidebar.
            let handle_visual = row![
                container(space::vertical().height(Fill))
                    .width(Length::Fixed(2.0))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_sidebar)),
                        ..container::Style::default()
                    }),
                container(space::vertical().height(Fill))
                    .width(Length::Fixed(line_width))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(line_color)),
                        ..container::Style::default()
                    }),
                container(space::vertical().height(Fill))
                    .width(Length::Fixed(right_pad))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_canvas)),
                        ..container::Style::default()
                    }),
            ]
            .width(Length::Fixed(6.0))
            .height(Fill);

            let resize_handle = mouse_area(handle_visual)
                .on_press(Message::StartSidebarResize)
                .on_double_click(Message::ResetSidebarWidth)
                .on_enter(Message::SidebarResizeHover(true))
                .on_exit(Message::SidebarResizeHover(false))
                .interaction(mouse::Interaction::ResizingHorizontally);

            row![self.view_sidebar(), resize_handle]
                .height(Fill)
                .into()
        } else {
            space::horizontal()
                .width(Length::Fixed(0.0))
                .height(Length::Fixed(0.0))
                .into()
        };
        let inspector_slot: Element<'_, Message> = if let Some(inspector_panel) = self.view_inspector_panel() {
            let border_subtle = self.palette.border_subtle;
            let accent = self.palette.accent;
            let bg_sidebar = self.palette.bg_sidebar;
            let bg_canvas = self.palette.bg_canvas;
            let active_line = self.inspector_resizing || self.inspector_resize_hovered;
            let line_color = if active_line { accent } else { border_subtle };
            let line_width = if active_line { 2.0 } else { 1.0 };
            let left_pad = if active_line { 2.0 } else { 3.0 };

            let insp_handle_visual = row![
                container(space::vertical().height(Fill))
                    .width(Length::Fixed(left_pad))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_canvas)),
                        ..container::Style::default()
                    }),
                container(space::vertical().height(Fill))
                    .width(Length::Fixed(line_width))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(line_color)),
                        ..container::Style::default()
                    }),
                container(space::vertical().height(Fill))
                    .width(Length::Fixed(2.0))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(bg_sidebar)),
                        ..container::Style::default()
                    }),
            ]
            .width(Length::Fixed(6.0))
            .height(Fill);

            let insp_resize_handle = mouse_area(insp_handle_visual)
                .on_press(Message::StartInspectorResize)
                .on_double_click(Message::ResetInspectorWidth)
                .on_enter(Message::InspectorResizeHover(true))
                .on_exit(Message::InspectorResizeHover(false))
                .interaction(mouse::Interaction::ResizingHorizontally);

            row![insp_resize_handle, inspector_panel]
                .height(Fill)
                .into()
        } else {
            space::horizontal()
                .width(Length::Fixed(0.0))
                .height(Length::Fixed(0.0))
                .into()
        };
        let swarm_slot: Element<'_, Message> = if let Some(swarm_panel) = self.view_swarm_panel() {
            swarm_panel
        } else {
            space::horizontal()
                .width(Length::Fixed(0.0))
                .height(Length::Fixed(0.0))
                .into()
        };
        let root_row = row![sidebar_slot, self.view_main(), inspector_slot, swarm_slot]
            .width(Fill)
            .height(Fill);

        let bg_canvas = self.palette.bg_canvas;
        let base: Element<'_, Message> = container(root_row)
            .width(Fill)
            .height(Fill)
            .style(move |_| container::Style {
                background: Some(Background::Color(bg_canvas)),
                ..container::Style::default()
            })
            .into();

        let mut root_stack = stack![base].width(Fill).height(Fill);

        // When sidebar is collapsed, show the high-contrast usage limits pill in the bottom-left corner.
        if !self.sidebar_open {
            let collapsed_limits = container(self.view_collapsed_usage_badge())
                .width(Fill)
                .height(Fill)
                .align_x(iced::alignment::Horizontal::Left)
                .align_y(iced::alignment::Vertical::Bottom)
                .padding(iced::Padding {
                    top: 0.0,
                    right: 0.0,
                    bottom: 14.0,
                    left: 14.0,
                });
            root_stack = root_stack.push(collapsed_limits);
        }

        if self.tos_modal_open {
            root_stack = root_stack.push(self.view_tos_modal());
        } else if self.swarm.delete_confirm_swarm_id.is_some() {
            root_stack = root_stack.push(self.view_swarm_delete_modal());
        } else if let Some(img_prev) = &self.image_preview {
            root_stack = root_stack.push(self.view_image_preview_modal(img_prev));
        } else if let Some(debug_idx) = self.debug_info_msg_idx {
            root_stack = root_stack.push(self.view_debug_info_modal(debug_idx));
        } else if let Some(preview) = &self.canvas_preview {
            root_stack = root_stack.push(self.view_canvas_preview_modal(preview));
        } else if self.search_modal_open {
            root_stack = root_stack.push(self.view_search_modal());
        } else if self.settings_modal_open {
            root_stack = root_stack.push(self.view_settings_modal());
        } else if self.settings_menu_open {
            root_stack = root_stack.push(self.view_settings_popover_overlay());
        } else if self.header_conv_menu_open {
            root_stack = root_stack.push(self.view_header_conv_menu_overlay());
        } else if self.more_menu_open {
            root_stack = root_stack.push(self.view_more_popover_overlay());
        } else if self.filter_menu_open {
            root_stack = root_stack.push(self.view_filter_popover_overlay());
        } else if self.conv_menu_target.is_some() {
            root_stack = root_stack.push(self.view_conv_menu_popover_overlay());
        }
        if let Some(prompt) = self.computer_use.prompt {
            root_stack = root_stack.push(self.view_computer_use_prompt(prompt));
        }
        root_stack.into()
    }
}
