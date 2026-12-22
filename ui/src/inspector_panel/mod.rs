#![allow(unused_imports)]
use std::collections::HashMap;

use iced::widget::{button, column, container, row, scrollable, space, text};
use iced::{Alignment, Background, Border, Element, Fill, Font, Length};

use crate::diff_viewer;
use crate::i18n::t;
use crate::icons::Icon;
use crate::ipc_inspector::{DiffsListResponse, TaskInfo};
use crate::theme::{AppTheme, font_medium};
use crate::{App, Message, ghost_btn_style, truncate_single_line};


mod part_2;
#[allow(unused_imports)]
pub use part_2::*;

pub const INSPECTOR_PANEL_WIDTH: f32 = 520.0;
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InspectorTab {
    TaskOutput(String),
    FileDiff(String),
    ReviewAll,
}
#[derive(Debug, Default)]
pub struct InspectorState {
    pub open: bool,
    pub active_tab: Option<InspectorTab>,
    pub tasks_by_conv: HashMap<String, Vec<TaskInfo>>,
    pub task_outputs: HashMap<String, (TaskInfo, Vec<String>)>,
    pub command_expanded: bool,
    pub tasks_popover_open: bool,
    pub files_list_expanded: bool,
    pub diffs_by_conv: HashMap<String, DiffsListResponse>,
    pub expanded_diff_gaps: HashMap<(String, usize), usize>,
    pub diff_line_limits: HashMap<String, usize>,
}
impl InspectorState {
    pub fn tasks_for(&self, conv_id: &str) -> &[TaskInfo] {
        self.tasks_by_conv
            .get(conv_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn running_tasks_for(&self, conv_id: &str) -> Vec<&TaskInfo> {
        self.tasks_for(conv_id)
            .iter()
            .filter(|t| t.is_running())
            .collect()
    }

    pub fn diffs_for(&self, conv_id: &str) -> Option<&DiffsListResponse> {
        self.diffs_by_conv.get(conv_id)
    }

    pub fn open_task(&mut self, task_id: String) {
        self.open = true;
        self.tasks_popover_open = false;
        self.active_tab = Some(InspectorTab::TaskOutput(task_id));
    }

    pub fn open_file_diff(&mut self, file_path: String) {
        self.open = true;
        self.tasks_popover_open = false;
        self.active_tab = Some(InspectorTab::FileDiff(file_path));
    }

    pub fn open_review_all(&mut self) {
        self.open = true;
        self.tasks_popover_open = false;
        self.active_tab = Some(InspectorTab::ReviewAll);
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn expand_gap(&mut self, file_path: String, gap_idx: usize, step: usize) {
        let entry = self
            .expanded_diff_gaps
            .entry((file_path, gap_idx))
            .or_insert(0);
        *entry = entry.saturating_add(step);
    }

    pub fn diff_line_limit(&self, file_path: &str, default_limit: usize) -> usize {
        self.diff_line_limits
            .get(file_path)
            .copied()
            .unwrap_or(default_limit)
    }

    pub fn show_more_diff_lines(&mut self, file_path: String, step: usize) {
        let base = if matches!(self.active_tab, Some(InspectorTab::ReviewAll)) {
            diff_viewer::REVIEW_ALL_INITIAL_LINES
        } else {
            diff_viewer::DEFAULT_DIFF_PAGE_LINES
        };
        let entry = self.diff_line_limits.entry(file_path).or_insert(base);
        *entry = entry.saturating_add(step);
    }
}
