use serde::{Deserialize, Serialize};

use crate::ipc::{request_json, url_encode_query};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TaskInfo {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub account_id: String,
    #[serde(default)]
    pub conversation_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub tool_name: String,
    #[serde(default)]
    pub status: String, // "running", "done", "failed", "killed"
    #[serde(default)]
    pub started_at_unix: i64,
    #[serde(default)]
    pub finished_at_unix: i64,
    #[serde(default)]
    pub exit_code: i32,
    #[serde(default)]
    pub line_count: usize,
}

impl TaskInfo {
    pub fn is_running(&self) -> bool {
        self.status == "running"
    }

    pub fn display_title(&self) -> &str {
        if !self.title.trim().is_empty() {
            self.title.trim()
        } else if !self.command.trim().is_empty() {
            self.command.trim()
        } else if !self.tool_name.trim().is_empty() {
            self.tool_name.trim()
        } else {
            self.id.as_str()
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TasksListResponse {
    #[serde(default)]
    pub tasks: Vec<TaskInfo>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TaskOutputResponse {
    #[serde(default)]
    pub task: TaskInfo,
    #[serde(default)]
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct CancelTaskResponse {
    #[serde(default)]
    pub ok: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct GoalItem {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub status: String, // "pending" | "in_progress" | "done"
    #[serde(default)]
    pub source: String, // "user" | "agent"
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct GoalState {
    #[serde(default)]
    pub account_id: String,
    #[serde(default)]
    pub conversation_id: String,
    #[serde(default)]
    pub main_goal: String,
    #[serde(default)]
    pub auto_continue: bool,
    #[serde(default)]
    pub goal_verified: bool,
    #[serde(default)]
    pub max_auto_turns: i32,
    #[serde(default)]
    pub auto_turns_used: i32,
    #[serde(default)]
    pub items: Vec<GoalItem>,
    #[serde(default)]
    pub updated_at_unix: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiffLine {
    #[serde(default)]
    pub kind: String, // "context" | "add" | "del"
    #[serde(default)]
    pub old_line: usize,
    #[serde(default)]
    pub new_line: usize,
    #[serde(default)]
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiffHunk {
    #[serde(default)]
    pub old_start: usize,
    #[serde(default)]
    pub old_count: usize,
    #[serde(default)]
    pub new_start: usize,
    #[serde(default)]
    pub new_count: usize,
    #[serde(default)]
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileDiffEntry {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub added: usize,
    #[serde(default)]
    pub removed: usize,
    #[serde(default)]
    pub hunks: Vec<DiffHunk>,
    #[serde(default)]
    pub full_lines: Vec<String>,
    #[serde(default)]
    pub updated_at_unix: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct DiffsListResponse {
    #[serde(default)]
    pub files: Vec<FileDiffEntry>,
    #[serde(default)]
    pub total_added: usize,
    #[serde(default)]
    pub total_removed: usize,
}

pub async fn list_conversation_tasks(conv_id: String) -> Result<(String, Vec<TaskInfo>), String> {
    let path = format!("/api/conversations/{}/tasks", url_encode_query(&conv_id));
    let resp: TasksListResponse = request_json("GET", &path, None).await?;
    Ok((conv_id, resp.tasks))
}

pub async fn get_task_output(task_id: String) -> Result<TaskOutputResponse, String> {
    let path = format!("/api/tasks/{}/output", url_encode_query(&task_id));
    request_json("GET", &path, None).await
}

pub async fn cancel_task(task_id: String) -> Result<String, String> {
    let path = format!("/api/tasks/{}/cancel", url_encode_query(&task_id));
    let resp: CancelTaskResponse = request_json("POST", &path, Some(b"{}")).await?;
    if resp.ok {
        Ok(task_id)
    } else {
        Err("Failed to cancel task".to_string())
    }
}

pub async fn get_conversation_goals(conv_id: String) -> Result<(String, GoalState), String> {
    let path = format!("/api/conversations/{}/goals", url_encode_query(&conv_id));
    let state: GoalState = request_json("GET", &path, None).await?;
    Ok((conv_id, state))
}

pub async fn put_conversation_goals(
    conv_id: String,
    state: GoalState,
) -> Result<(String, GoalState), String> {
    let path = format!("/api/conversations/{}/goals", url_encode_query(&conv_id));
    let body = serde_json::to_vec(&state).map_err(|e| format!("Serialize goals failed: {e}"))?;
    let saved: GoalState = request_json("PUT", &path, Some(&body)).await?;
    Ok((conv_id, saved))
}

pub async fn get_conversation_diffs(
    conv_id: String,
) -> Result<(String, DiffsListResponse), String> {
    let path = format!("/api/conversations/{}/diffs", url_encode_query(&conv_id));
    let resp: DiffsListResponse = request_json("GET", &path, None).await?;
    Ok((conv_id, resp))
}
