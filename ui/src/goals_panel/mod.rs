#![allow(unused_imports)]
use std::collections::{HashMap, HashSet};

use iced::widget::{button, column, container, row, space, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Fill};

use crate::i18n::t;
use crate::icons::Icon;
use crate::ipc_inspector::{GoalItem, GoalState};
use crate::theme::font_medium;
use crate::{App, Message, ghost_btn_style, truncate_single_line};


mod part_2;
#[allow(unused_imports)]
pub use part_2::*;

pub const DEFAULT_MAX_AUTO_TURNS: i32 = 8;
#[derive(Debug, Default)]
pub struct GoalsPanelState {
    pub by_conv: HashMap<String, GoalState>,
    pub collapsed_by_conv: HashSet<String>,
    pub editor_open: bool,
    pub main_goal_draft: String,
    pub new_task_draft: String,
    pub loop_paused: HashSet<String>,
    pub next_local_item_seq: u64,
    pub req_seq_by_conv: HashMap<String, u64>,
}
impl GoalsPanelState {
    pub fn next_req_seq(&mut self, conv_id: &str) -> u64 {
        let entry = self.req_seq_by_conv.entry(conv_id.to_string()).or_insert(0);
        *entry = entry.wrapping_add(1).max(1);
        *entry
    }

    pub fn is_latest_seq(&self, conv_id: &str, seq: u64) -> bool {
        seq >= self.req_seq_by_conv.get(conv_id).copied().unwrap_or(0)
    }

    pub fn next_local_id(&mut self, conv_id: &str) -> String {
        loop {
            self.next_local_item_seq = self.next_local_item_seq.wrapping_add(1).max(1);
            let candidate = format!("local_{}", self.next_local_item_seq);
            let collides = self
                .by_conv
                .get(conv_id)
                .is_some_and(|st| st.items.iter().any(|it| it.id == candidate));
            if !collides {
                return candidate;
            }
        }
    }

    pub fn state_for(&self, conv_id: &str) -> Option<&GoalState> {
        self.by_conv.get(conv_id)
    }

    pub fn ensure_mut(&mut self, conv_id: &str) -> &mut GoalState {
        self.by_conv
            .entry(conv_id.to_string())
            .or_insert_with(|| GoalState {
                conversation_id: conv_id.to_string(),
                max_auto_turns: DEFAULT_MAX_AUTO_TURNS,
                ..GoalState::default()
            })
    }

    pub fn toggle_collapsed(&mut self, conv_id: &str) {
        if !self.collapsed_by_conv.remove(conv_id) {
            self.collapsed_by_conv.insert(conv_id.to_string());
        }
    }

    pub fn is_paused(&self, conv_id: &str) -> bool {
        self.loop_paused.contains(conv_id)
    }

    pub fn toggle_pause(&mut self, conv_id: &str) {
        if !self.loop_paused.remove(conv_id) {
            self.loop_paused.insert(conv_id.to_string());
        }
    }
}
/// Returns `(done_count, total_count)` for checklist items.
pub(crate) fn count_steps(state: &GoalState) -> (usize, usize) {
    let total = state.items.len();
    let done = state.items.iter().filter(|i| i.status == "done").count();
    (done, total)
}
/// Returns true if the Goal-Loop should automatically send a continuation prompt.
pub(crate) fn should_auto_continue(
    state: &GoalState,
    paused: bool,
    had_error: bool,
    needs_approval: bool,
) -> bool {
    if !state.auto_continue || paused || had_error || needs_approval {
        return false;
    }
    let has_goal = !state.main_goal.trim().is_empty();
    let has_unfinished = state.items.iter().any(|i| i.status != "done");
    if !has_goal && !has_unfinished {
        return false;
    }
    if state.goal_verified && !has_unfinished {
        return false;
    }
    let limit = if state.max_auto_turns > 0 {
        state.max_auto_turns
    } else {
        DEFAULT_MAX_AUTO_TURNS
    };
    state.auto_turns_used < limit
}
/// Prepends the active Main Goal & user/agent checklist to an outgoing prompt
/// so the agent plans against it and keeps `artifacts/planner/task.md` updated.
pub(crate) fn format_goal_context_prefix(state: &GoalState) -> Option<String> {
    let main_goal = state.main_goal.trim();
    if main_goal.is_empty() && state.items.is_empty() {
        return None;
    }
    let mut out = String::from("[Active Goals & Task Plan]\n");
    if !main_goal.is_empty() {
        out.push_str(&format!("Main Goal: {main_goal}\n"));
    }
    if !state.items.is_empty() {
        out.push_str("Current Checklist:\n");
        for item in &state.items {
            let mark = match item.status.as_str() {
                "done" => "x",
                "in_progress" => "/",
                _ => " ",
            };
            out.push_str(&format!("- [{mark}] {}\n", item.text));
        }
    }
    out.push_str(
        "Maintain progress in `$GEMINI_WORKSPACE_DIR/artifacts/planner/task.md` using `- [ ]`, `- [/]`, `- [x]`. \
         When all steps are complete, verify whether the Main Goal is fully satisfied and state clearly if it is achieved.\n\n",
    );
    Some(out)
}
/// Builds the Goal-Loop continuation prompt when unfinished tasks remain or the Main Goal is not yet verified.
pub(crate) fn build_continuation_prompt(state: &GoalState) -> String {
    let mut out = String::from("[Goal-Loop Auto-Continue]\n");
    if !state.main_goal.trim().is_empty() {
        out.push_str(&format!("Main Goal: {}\n", state.main_goal.trim()));
    }
    let remaining: Vec<&GoalItem> = state.items.iter().filter(|i| i.status != "done").collect();
    if !remaining.is_empty() {
        out.push_str("Remaining unfinished tasks:\n");
        for item in remaining {
            let mark = if item.status == "in_progress" { "/" } else { " " };
            out.push_str(&format!("- [{mark}] {}\n", item.text));
        }
        out.push_str(
            "Continue executing the remaining tasks, update `$GEMINI_WORKSPACE_DIR/artifacts/planner/task.md`, \
             and verify whether the Main Goal is completely achieved.\n",
        );
    } else {
        out.push_str(
            "All checklist items are marked done. Verify strictly whether the Main Goal above is completely achieved. \
             If anything is missing or broken, add the needed steps to `$GEMINI_WORKSPACE_DIR/artifacts/planner/task.md` and fix it; \
             otherwise confirm explicitly: GOAL_VERIFIED.\n",
        );
    }
    out
}
/// Detects whether an assistant reply explicitly confirms goal verification
/// as a standalone or affirmative marker (rejecting negated lines).
pub(crate) fn reply_confirms_goal_verified(reply: &str) -> bool {
    pub(super) const NEGATIVES: &[&str] = &[
        "not", "never", "cannot", "can't", "won't", "don't", "do not", "doesn't", "isn't",
        "aren't", "without", "не", "нет", "нельзя",
    ];
    for raw_line in reply.lines() {
        let trimmed = raw_line.trim().trim_end_matches(['.', '!', '`', '*', ' ']);
        if let Some(prefix) = trimmed.strip_suffix("GOAL_VERIFIED") {
            let lower = prefix.to_lowercase();
            let words: Vec<&str> = lower
                .split(|c: char| !c.is_alphanumeric() && c != '\'')
                .filter(|w| !w.is_empty())
                .collect();
            let has_negation = NEGATIVES.iter().any(|neg| {
                if neg.contains(' ') {
                    lower.contains(neg)
                } else {
                    words.contains(neg)
                }
            });
            if !has_negation {
                return true;
            }
        }
    }
    false
}
