#![allow(unused_imports)]
use super::*;
use iced::futures::{SinkExt, Stream, StreamExt};
use iced::stream;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;


pub async fn get_terms_of_service() -> Result<TermsOfServiceResponse, String> {
    request_json("GET", "/v1/tos", None).await
}
pub async fn accept_terms_of_service(tos_version: i32, tos_version_no: i64) -> Result<(), String> {
    let body = serde_json::to_vec(&AcceptTosRequest {
        tos_version,
        tos_version_no,
    })
    .map_err(|e| format!("Failed to serialize JSON: {e}"))?;
    let _: serde_json::Value = request_json("POST", "/v1/tos/accept", Some(&body)).await?;
    Ok(())
}
pub async fn list_conversations(page_size: usize) -> Result<ListConversationsResponse, String> {
    request_json(
        "GET",
        &format!("/v1/conversations?page_size={page_size}"),
        None,
    )
    .await
}
pub async fn list_conversations_page(
    page_size: usize,
    page_token: String,
) -> Result<ListConversationsResponse, String> {
    let enc = url_encode_query(page_token.trim());
    request_json(
        "GET",
        &format!("/v1/conversations?page_size={page_size}&page_token={enc}"),
        None,
    )
    .await
}
pub async fn search_conversations(query: String) -> Result<SearchResponse, String> {
    let q = url_encode_query(query.trim());
    request_json("GET", &format!("/v1/conversations/search?q={q}"), None).await
}
pub async fn list_turns(conv_id: String, page_size: usize) -> Result<ListTurnsResponse, String> {
    let enc_id = url_encode_query(&conv_id);
    request_json(
        "GET",
        &format!("/v1/conversations/{enc_id}/turns?page_size={page_size}"),
        None,
    )
    .await
}
pub async fn delete_conversation(conv_id: String) -> Result<String, String> {
    let enc_id = url_encode_query(&conv_id);
    let _: serde_json::Value =
        request_json("DELETE", &format!("/v1/conversations/{enc_id}"), None).await?;
    Ok(conv_id)
}
pub async fn rename_conversation(conv_id: String, title: String) -> Result<(String, String), String> {
    let enc_id = url_encode_query(&conv_id);
    let body = serde_json::to_vec(&serde_json::json!({ "title": title }))
        .map_err(|e| e.to_string())?;
    let _: serde_json::Value = request_json(
        "PATCH",
        &format!("/v1/conversations/{enc_id}"),
        Some(&body),
    )
    .await?;
    Ok((conv_id, title))
}
pub async fn pin_conversation(conv_id: String, pinned: bool) -> Result<(String, bool), String> {
    let enc_id = url_encode_query(&conv_id);
    let body = serde_json::to_vec(&serde_json::json!({ "pinned": pinned }))
        .map_err(|e| e.to_string())?;
    let _: serde_json::Value = request_json(
        "PATCH",
        &format!("/v1/conversations/{enc_id}"),
        Some(&body),
    )
    .await?;
    Ok((conv_id, pinned))
}
pub async fn list_notebooks() -> Result<NotebooksResponse, String> {
    request_json("GET", "/v1/notebooks", None).await
}
pub async fn upsert_notebook(nb: Notebook) -> Result<Notebook, String> {
    let body = serde_json::to_vec(&nb).map_err(|e| e.to_string())?;
    request_json("POST", "/v1/notebooks", Some(&body)).await
}
pub async fn delete_notebook(id: String) -> Result<String, String> {
    let enc_id = url_encode_query(&id);
    let _: serde_json::Value =
        request_json("DELETE", &format!("/v1/notebooks/{enc_id}"), None).await?;
    Ok(id)
}
pub async fn list_schedules() -> Result<SchedulesResponse, String> {
    request_json("GET", "/v1/schedules", None).await
}
pub async fn create_schedule(task: ScheduledTask) -> Result<ScheduledTask, String> {
    let body = serde_json::to_vec(&task).map_err(|e| e.to_string())?;
    request_json("POST", "/v1/schedules", Some(&body)).await
}
pub async fn patch_schedule(id: String, enabled: bool) -> Result<ScheduledTask, String> {
    let enc_id = url_encode_query(&id);
    let body = serde_json::to_vec(&serde_json::json!({ "enabled": enabled }))
        .map_err(|e| e.to_string())?;
    request_json("PATCH", &format!("/v1/schedules/{enc_id}"), Some(&body)).await
}
pub async fn delete_schedule(id: String) -> Result<String, String> {
    let enc_id = url_encode_query(&id);
    let _: serde_json::Value =
        request_json("DELETE", &format!("/v1/schedules/{enc_id}"), None).await?;
    Ok(id)
}
pub async fn run_schedule_now(id: String) -> Result<ScheduleRunResult, String> {
    let enc_id = url_encode_query(&id);
    request_json("POST", &format!("/v1/schedules/{enc_id}/run"), Some(b"{}")).await
}
pub async fn list_library() -> Result<LibraryResponse, String> {
    request_json("GET", "/v1/library", None).await
}
pub async fn fetch_library_image(url: String) -> Result<Vec<u8>, String> {
    let q = url_encode_query(&url);
    request_bytes("GET", &format!("/v1/library/image?url={q}"), None).await
}
pub async fn fetch_remote_file_bytes(url: String) -> Result<Vec<u8>, String> {
    let q = url_encode_query(&url);
    request_bytes("GET", &format!("/v1/media/download?url={q}"), None).await
}
pub async fn trigger_chat_turn_background(req: ChatStreamRequest) -> Result<(), String> {
    let body = serde_json::to_vec(&req).map_err(|e| e.to_string())?;
    let _ = request_bytes("POST", "/v1/chat/stream", Some(&body)).await?;
    Ok(())
}
pub async fn get_preferences() -> Result<UIPreferences, String> {
    request_json("GET", "/v1/preferences", None).await
}
pub async fn save_preferences(patch: serde_json::Value) -> Result<UIPreferences, String> {
    let body = serde_json::to_vec(&patch).map_err(|e| e.to_string())?;
    request_json("PATCH", "/v1/preferences", Some(&body)).await
}
pub async fn get_usage() -> Result<UsageInfo, String> {
    request_json("GET", "/v1/usage", None).await
}
pub async fn get_quota() -> Result<GeminiQuotaResult, String> {
    request_json("GET", "/v1/quota", None).await
}
pub async fn list_skills(force_refresh: bool) -> Result<ListSkillsResponse, String> {
    let path = if force_refresh {
        "/v1/skills?refresh=1"
    } else {
        "/v1/skills"
    };
    request_json("GET", path, None).await
}
pub async fn set_skill_enabled(skill_id: String, enabled: bool) -> Result<RemoteSkill, String> {
    let enc_id = url_encode_query(&skill_id);
    let body = serde_json::to_vec(&serde_json::json!({ "enabled": enabled }))
        .map_err(|e| e.to_string())?;
    let resp: SetSkillEnabledResponse =
        request_json("PATCH", &format!("/v1/skills/{enc_id}"), Some(&body)).await?;
    Ok(resp.skill)
}
pub async fn branch_conversation(
    conv_id: String,
    req_id: String,
    resp_id: String,
) -> Result<ConversationSummary, String> {
    let enc_id = url_encode_query(&conv_id);
    let body = serde_json::to_vec(&serde_json::json!({
        "request_id": req_id,
        "response_id": resp_id,
    }))
    .map_err(|e| e.to_string())?;
    let resp: BranchConversationResponse = request_json(
        "POST",
        &format!("/v1/conversations/{enc_id}/branch"),
        Some(&body),
    )
    .await?;
    Ok(resp.conversation)
}
pub async fn share_conversation(conv_id: String, title: String) -> Result<ShareResponse, String> {
    let enc_id = url_encode_query(&conv_id);
    let body = serde_json::to_vec(&serde_json::json!({ "title": title }))
        .map_err(|e| e.to_string())?;
    request_json(
        "POST",
        &format!("/v1/conversations/{enc_id}/share"),
        Some(&body),
    )
    .await
}
pub async fn mark_conversation_unread(
    conv_id: String,
    unread: bool,
) -> Result<(String, bool), String> {
    let enc_id = url_encode_query(&conv_id);
    let body = serde_json::to_vec(&serde_json::json!({ "unread": unread }))
        .map_err(|e| e.to_string())?;
    let _: serde_json::Value = request_json(
        "PATCH",
        &format!("/v1/conversations/{enc_id}"),
        Some(&body),
    )
    .await?;
    Ok((conv_id, unread))
}
pub async fn send_feedback(
    conv_id: String,
    req_id: String,
    resp_id: String,
    positive: bool,
) -> Result<(), String> {
    let body = serde_json::to_vec(&serde_json::json!({
        "conversation_id": conv_id,
        "request_id": req_id,
        "response_id": resp_id,
        "positive": positive,
    }))
    .map_err(|e| e.to_string())?;
    let _: serde_json::Value = request_json("POST", "/v1/feedback", Some(&body)).await?;
    Ok(())
}
pub async fn add_recommended_schedule(
    id: String,
    title: String,
    description: String,
    prompt: String,
) -> Result<String, String> {
    let body = serde_json::to_vec(&serde_json::json!({
        "id": id,
        "title": title,
        "description": description,
        "prompt": prompt,
    }))
    .map_err(|e| e.to_string())?;
    let _: serde_json::Value =
        request_json("POST", "/v1/schedules/recommended", Some(&body)).await?;
    Ok(title)
}
pub async fn add_conversation_to_notebook(
    notebook_id: String,
    conv_id: String,
) -> Result<(), String> {
    let enc_nb = url_encode_query(&notebook_id);
    let body = serde_json::to_vec(&serde_json::json!({ "conversation_id": conv_id }))
        .map_err(|e| e.to_string())?;
    let _: serde_json::Value = request_json(
        "POST",
        &format!("/v1/notebooks/{enc_nb}/conversations"),
        Some(&body),
    )
    .await?;
    Ok(())
}
pub async fn abort_generation(conv_id: String, req_id: String) -> Result<(), String> {
    let body = serde_json::to_vec(&serde_json::json!({
        "conversation_id": conv_id,
        "request_id": req_id,
    }))
    .map_err(|e| e.to_string())?;
    let _: serde_json::Value = request_json("POST", "/v1/chat/abort", Some(&body)).await?;
    Ok(())
}
/// Pins or unpins multiple conversations in a single request (1.153 BatchPinConversations).
#[allow(dead_code)]
pub async fn batch_pin_conversations(
    conversation_ids: Vec<String>,
    pinned: bool,
) -> Result<(), String> {
    let body = serde_json::to_vec(&serde_json::json!({
        "conversation_ids": conversation_ids,
        "pinned": pinned,
    }))
    .map_err(|e| e.to_string())?;
    let _: serde_json::Value =
        request_json("POST", "/v1/conversations/batch-pin", Some(&body)).await?;
    Ok(())
}
/// Lists external AI conversation import history (1.153 ListImports).
pub async fn list_imports(refresh: bool) -> Result<Vec<ImportEntry>, String> {
    let path = if refresh {
        "/v1/imports?refresh=1"
    } else {
        "/v1/imports"
    };
    let resp: ListImportsResponse = request_json("GET", path, None).await?;
    Ok(resp.entries)
}
/// Deletes a specific external AI import history entry (1.153 DeleteImport).
pub async fn delete_import(import_id: String) -> Result<(), String> {
    let path = format!("/v1/imports/{}", url_encode_query(&import_id));
    let _: serde_json::Value = request_json("DELETE", &path, None).await?;
    Ok(())
}
// =========================================================================
// Gemini 1.156 agent (Monothread continuous chat & VegaTasks background runs)
// =========================================================================

#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct MonothreadTopicCluster {
    #[serde(default)]
    pub cluster_id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub start_request_id: String,
    #[serde(default)]
    pub end_request_id: String,
    #[serde(default)]
    pub turn_count: i32,
    #[serde(default)]
    pub start_unix: i64,
    #[serde(default)]
    pub end_unix: i64,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct MonothreadTosConsentCard {
    #[serde(default)]
    pub tos_version_no: i64,
    #[serde(default)]
    pub header_text: String,
    #[serde(default)]
    pub bullet_markdown: String,
    #[serde(default)]
    pub footer_markdown: String,
    #[serde(default)]
    pub continue_label: String,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct MonothreadConnectAppsCard {
    #[serde(default)]
    pub header_text: String,
    #[serde(default)]
    pub body_text: String,
    #[serde(default)]
    pub connect_label: String,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct MonothreadConversation {
    #[serde(default)]
    pub conversation_id: String,
    #[serde(default)]
    pub turns: Vec<ConversationTurn>,
    #[serde(default)]
    pub older_page_token: String,
    #[serde(default)]
    pub in_flight_request_id: String,
    #[serde(default)]
    pub active_interaction_id: String,
    #[serde(default)]
    pub tos_consent_card: Option<MonothreadTosConsentCard>,
    #[serde(default)]
    pub connect_apps_card: Option<MonothreadConnectAppsCard>,
    #[serde(default)]
    pub topic_clusters: Vec<MonothreadTopicCluster>,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct VegaTask {
    #[serde(default)]
    pub task_id: String,
    #[serde(default)]
    pub revision: i64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub status: i32,
    #[serde(default)]
    pub status_label: String,
    #[serde(default)]
    pub schedule_summary: String,
    #[serde(default)]
    pub next_run_unix: i64,
    #[serde(default)]
    pub conversation_id: String,
    #[serde(default)]
    pub supports_run_now: bool,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct VegaChoiceOption {
    #[serde(default)]
    pub option_id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub subtitle: String,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct VegaPendingInput {
    #[serde(default)]
    pub input_id: String,
    #[serde(default)]
    pub action_chip_label: String,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub options: Vec<VegaChoiceOption>,
    #[serde(default)]
    pub allow_free_text: bool,
    #[serde(default)]
    pub review_heading: String,
    #[serde(default)]
    pub confirm_label: String,
    #[serde(default)]
    pub pending_hash: String,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct VegaTrajectoryStep {
    #[serde(default)]
    pub state: i32,
    #[serde(default)]
    pub state_label: String,
    #[serde(default)]
    pub timestamp_unix: i64,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub narration_markdown: String,
}
