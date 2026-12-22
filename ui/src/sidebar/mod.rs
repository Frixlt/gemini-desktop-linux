#![allow(unused_imports)]
use crate::glow::{AvatarCircleMask, UsageLimitsRing};
use crate::i18n::{t, Locale};
use crate::icons::{Icon, sparkle_color};
use crate::ipc::{ConversationSummary, UsageBucket, UsageInfo};
use crate::pages::format_usage_reset_secs;
use crate::theme::{AppTheme, font_medium, font_regular, font_semibold};
use crate::{
    ActiveSection, App, ConvFilter, Message, SIDEBAR_MIN_WIDTH, ghost_btn_style,
    sidebar_text_units, truncate_single_line,
};
use iced::widget::{
    button, canvas, column, container, image, mouse_area, row, scrollable, space, stack, text,
    text_input, tooltip,
};
use iced::{Alignment, Background, Border, Color, ContentFit, Element, Fill, Length, Padding};

/// Height of one sidebar footer status line (11px text).
const FOOTER_STATUS_LINE_HEIGHT: f32 = 15.0;

/// Available character-width units for the footer status text (ASCII 1, CJK 2).
/// Overflowing text is clipped anyway, so this only determines where the ellipsis (`…`) is placed.
mod conv_item;
mod conv_item_rename;
mod conversations;
mod footer;
mod grouping;
mod nav;
mod usage_ring;
#[cfg(test)]
mod tests;

pub(crate) use grouping::{group_subagents_into_folders, strip_workspace_context_prefix};
use grouping::SUBAGENT_COLLAPSED_CAP;

fn footer_status_units(sidebar_width: f32) -> usize {
    // Sidebar border/padding (22) + profile bar padding (10) + gear (34+6) + trigger padding (12)
    // + avatar (32+10) + status dot (7+4)
    const CHROME_PX: f32 = 137.0;
    // Conservative width estimate for one unit of 11px text.
    const UNIT_PX: f32 = 6.6;
    let units = ((sidebar_width - CHROME_PX) / UNIT_PX).floor().max(0.0) as usize;
    // Reserve one unit for the ellipsis.
    units.saturating_sub(1).max(6)
}

impl App {
    /// Left sidebar mirroring the official Gemini desktop app 1:1.
    pub(crate) fn view_sidebar(&self) -> Element<'_, Message> {
        let pal = &self.palette;
        let bg_sidebar = pal.bg_sidebar;
        let text_primary = pal.text_primary;

        let header = self.view_sidebar_top_header();
        let (nav_col, nb_col) = self.view_sidebar_nav_and_notebooks();
        let (conv_header, conv_col) = self.view_sidebar_conversations();
        // Combine navigation, notebooks, and conversation list in one scroll container (matching the original app).
        // Add 8px right padding so the thin scrollbar doesn't overlap or clip the filter and ⋮ icons.
        let scroll_content = column![nav_col, nb_col, conv_header, conv_col]
            .spacing(2)
            .padding(Padding {
                top: 0.0,
                right: 8.0,
                bottom: 0.0,
                left: 0.0,
            })
            .width(Fill);

        let body_scroll = scrollable(scroll_content)
            .height(Fill)
            .width(Fill)
            .on_scroll(|vp| Message::SidebarScrolled(vp.absolute_offset().y))
            .direction(scrollable::Direction::Vertical(
                scrollable::Scrollbar::default().width(4).scroller_width(4),
            ))
            .style(move |_, status| AppTheme::subtle_scrollable_style_with_fg(text_primary, status));

        let profile_bar = self.view_sidebar_footer();
        container(
            column![header, body_scroll, profile_bar]
                .spacing(8)
                .padding(Padding {
                    top: 10.0,
                    right: 10.0,
                    bottom: 8.0,
                    left: 10.0,
                }),
        )
        .width(Length::Fixed(
            (self.sidebar_width - 2.0).max(SIDEBAR_MIN_WIDTH - 2.0),
        ))
        .height(Fill)
        .style(move |_| container::Style {
            background: Some(Background::Color(bg_sidebar)),
            ..container::Style::default()
        })
        .into()
    }

    pub(crate) fn filtered_conversations(&self) -> Vec<&ConversationSummary> {
        self.conversations
            .iter()
            .filter(|c| match self.conv_filter {
                ConvFilter::All => true,
                ConvFilter::ChatsOnly => !c.is_subagent_conversation(),
                ConvFilter::AgentsOnly => c.is_subagent_conversation(),
                ConvFilter::Ready => !c.has_unread && !c.is_state_waiting_for_user(),
                ConvFilter::NeedsAttention => c.has_unread || c.is_state_waiting_for_user(),
                ConvFilter::InProgress => {
                    self.is_conv_summary_in_progress(c) || c.is_state_running()
                }
                ConvFilter::PinnedOnly => c.pinned,
            })
            .collect()
    }

}
