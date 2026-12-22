#![allow(unused_imports)]
use super::*;
use iced::futures::{SinkExt, Stream, StreamExt};
use iced::stream;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;


#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct SearchHit {
    pub conversation_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub snippet: String,
    #[serde(default)]
    pub request_id: String,
}
#[derive(Debug, Clone, Deserialize)]
pub struct SearchResponse {
    #[serde(default)]
    pub hits: Vec<SearchHit>,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Notebook {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub emoji: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub sources: Vec<String>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub source_count: usize,
    #[serde(default)]
    pub is_remote: bool,
    #[serde(default)]
    pub conversation_ids: Vec<String>,
    #[serde(default)]
    pub updated_at_unix: i64,
}
#[derive(Debug, Clone, Deserialize)]
pub struct NotebooksResponse {
    #[serde(default)]
    pub notebooks: Vec<Notebook>,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScheduledTask {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub schedule_type: String,
    #[serde(default)]
    pub time_of_day: String,
    #[serde(default)]
    pub schedule_desc: String,
    #[serde(default)]
    pub is_remote: bool,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub last_run_unix: i64,
    #[serde(default)]
    pub last_conversation_id: String,
    #[serde(default)]
    pub last_status: String,
    #[serde(default)]
    pub last_excerpt: String,
    #[serde(default)]
    pub created_at_unix: i64,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct RecommendedSchedule {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub prompt: String,
}
#[derive(Debug, Clone, Deserialize)]
pub struct SchedulesResponse {
    #[serde(default)]
    pub schedules: Vec<ScheduledTask>,
    #[serde(default)]
    pub recommended: Vec<RecommendedSchedule>,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct ScheduleRunResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub conversation_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub excerpt: String,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct LibraryEntry {
    pub id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub preview: String,
    #[serde(default)]
    pub content_preview: String,
    #[serde(default)]
    pub is_remote: bool,
    #[serde(default)]
    pub conversation_id: String,
    #[serde(default)]
    pub created_at_unix: i64,
}
#[derive(Debug, Clone, Deserialize)]
pub struct LibraryResponse {
    #[serde(default)]
    pub items: Vec<LibraryEntry>,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct UsageBucket {
    #[serde(default)]
    pub bucket_type: i32,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub used_ratio: f32,
    #[serde(default)]
    pub reset_at_unix: i64,
    #[serde(default)]
    pub remaining_val: i64,
    #[serde(default)]
    pub max_val: i64,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct UsageInfo {
    #[serde(default)]
    pub buckets: Vec<UsageBucket>,
    #[serde(default)]
    pub notice_text: String,
    #[serde(default)]
    pub support_url: String,
}
pub(super) fn default_close_to_tray() -> bool {
    true
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct UIPreferences {
    #[serde(default)]
    pub selected_model_id: String,
    #[serde(default)]
    pub thinking_level: i32,
    #[serde(default)]
    pub theme_mode: String,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub personal_intelligence: bool,
    #[serde(default)]
    pub custom_instructions: String,
    #[serde(default = "default_close_to_tray")]
    pub close_to_tray: bool,
    /// Open the app and new chats in Task mode.
    #[serde(default)]
    pub start_in_task_mode: bool,
    #[serde(default)]
    pub sidebar_width: u16,
    #[serde(default)]
    pub subagent_folder_mode: bool,
    #[serde(default)]
    pub auto_approve_confirmations: bool,
    #[serde(default)]
    pub auto_bind_subagents_to_pc: bool,
    /// Model and thinking level used by the quick bar in normal mode.
    #[serde(default)]
    pub quick_model_id: String,
    #[serde(default)]
    pub quick_thinking_level: Option<i32>,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ShareResponse {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub remote: bool,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct BranchConversationResponse {
    #[serde(default)]
    pub conversation: ConversationSummary,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct RemoteSkill {
    #[serde(default)]
    pub skill_id: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub is_draft: bool,
    #[serde(default)]
    pub is_shared: bool,
    #[serde(default)]
    pub updated_at_unix: i64,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ListSkillsResponse {
    #[serde(default)]
    pub skills: Vec<RemoteSkill>,
    #[serde(default)]
    pub next_page_token: String,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SetSkillEnabledResponse {
    #[serde(default)]
    pub skill: RemoteSkill,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct QuotaContext {
    #[serde(default)]
    pub mode: i32,
    #[serde(default)]
    pub action: i32,
    #[serde(default)]
    pub user_tier: i32,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct GeminiQuotaItem {
    #[serde(default)]
    pub context: QuotaContext,
    #[serde(default)]
    pub unit: i32,
    #[serde(default)]
    pub percentage: i32,
    #[serde(default)]
    pub next_refill_at_unix: i64,
    #[serde(default)]
    pub available_quota: f32,
    #[serde(default)]
    pub max_quota: f32,
    #[serde(default)]
    pub banner_text: String,
    #[serde(default)]
    pub subtitle_text: String,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct GeminiQuotaResult {
    #[serde(default)]
    pub quotas: Vec<GeminiQuotaItem>,
    #[serde(default)]
    pub best_bard_mode_for_next_turn: String,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct TurnAttachment {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub mime_type: String,
    #[serde(default)]
    pub width: i32,
    #[serde(default)]
    pub height: i32,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct GeneratedImage {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub placeholder_id: String,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct TurnArtifact {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub url: String,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct FollowUpPrompt {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub query: String,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct ElicitationItem {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub query: String,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct ElicitationsGroup {
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub items: Vec<ElicitationItem>,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct ResponseSegmentBreak {
    #[serde(default)]
    pub previous_segment_id: String,
    #[serde(default)]
    pub previous_created_timestamp_micros: i64,
    #[serde(default)]
    pub next_segment_id: String,
    #[serde(default)]
    pub next_created_timestamp_micros: i64,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct CollapsedBrowserBlock {
    #[serde(default)]
    pub state: i32,
    #[serde(default)]
    pub conversation_id: String,
    #[serde(default)]
    pub request_id: String,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct ImportEntry {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub import_timestamp_unix: i64,
    #[serde(default)]
    pub conversation_ids: Vec<String>,
    #[serde(default)]
    pub conversation_count: usize,
    #[serde(default)]
    pub status: i32,
    #[serde(default)]
    pub status_label: String,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ListImportsResponse {
    #[serde(default)]
    pub entries: Vec<ImportEntry>,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct ToolConfirmation {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub approve_text: String,
    #[serde(default)]
    pub deny_text: String,
}
