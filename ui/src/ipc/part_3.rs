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
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ConversationTurn {
    #[serde(default)]
    pub conversation_id: String,
    #[serde(default)]
    pub request_id: String,
    #[serde(default)]
    pub response_id: String,
    #[serde(default)]
    pub user_text: String,
    #[serde(default)]
    pub quoted_text: String,
    #[serde(default)]
    pub user_attachments: Vec<TurnAttachment>,
    #[serde(default)]
    pub model_text: String,
    #[serde(default)]
    pub thoughts: String,
    #[serde(default)]
    pub status_text: String,
    #[serde(default)]
    pub tool_activities: Vec<RemoteToolActivity>,
    #[serde(default)]
    pub generated_images: Vec<GeneratedImage>,
    #[serde(default)]
    pub model_files: Vec<TurnAttachment>,
    #[serde(default)]
    pub artifacts: Vec<TurnArtifact>,
    #[serde(default)]
    pub follow_up: Option<FollowUpPrompt>,
    #[serde(default)]
    pub elicitations: Option<ElicitationsGroup>,
    #[serde(default)]
    pub confirmation_request: Option<ToolConfirmation>,
    #[serde(default)]
    pub is_scheduled_run: bool,
    #[serde(default)]
    pub scheduled_title: String,
    #[serde(default)]
    pub model_attribution: String,
    #[serde(default)]
    pub model_display_name: String,
    #[serde(default)]
    pub memory_saved: bool,
    #[serde(default)]
    pub segment_breaks: Vec<ResponseSegmentBreak>,
    #[serde(default)]
    pub collapsed_browsers: Vec<CollapsedBrowserBlock>,
    #[serde(default)]
    pub aborted: bool,
    #[serde(default)]
    pub timestamp_unix: i64,
}
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ListTurnsResponse {
    #[serde(default)]
    pub turns: Vec<ConversationTurn>,
}
#[derive(Debug, Clone, Serialize)]
pub struct ChatStreamRequest {
    pub text: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub quoted_text: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub conversation_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub parent_request_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub parent_response_id: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub temporary: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub bot_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub project_id: String,
    #[serde(skip_serializing_if = "is_zero_i32")]
    pub mode_category: i32,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub mode_variant_id: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub skip_thinking: bool,
    #[serde(skip_serializing_if = "is_zero_i32")]
    pub thinking_level: i32,
    #[serde(skip_serializing_if = "is_zero_i32")]
    pub feature_mode: i32,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub personal_intelligence: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub agent_task: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub agent_direct_message: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub target_device_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub target_device_name: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub file_paths: Vec<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub fast_computer_use: bool,
}
pub(super) fn is_zero_i32(v: &i32) -> bool {
    *v == 0
}
#[allow(dead_code)]
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct RemoteToolActivity {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub explanation: String,
    #[serde(default)]
    pub namespace: String,
    #[serde(default)]
    pub tool_name: String,
    #[serde(default)]
    pub policy_blocked: bool,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub output: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub duration_ms: i64,
    #[serde(default)]
    pub failed: bool,
    #[serde(default)]
    pub viewed_images: Vec<String>,
    #[serde(default)]
    pub search_results: Vec<String>,
}
#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct ChatStreamChunk {
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub conversation_id: String,
    #[serde(default)]
    pub request_id: String,
    #[serde(default)]
    pub response_id: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub delta: String,
    #[serde(default)]
    pub thoughts: String,
    #[serde(default)]
    pub thoughts_delta: String,
    #[serde(default)]
    pub status_text: String,
    #[serde(default)]
    pub tool_activities: Vec<RemoteToolActivity>,
    #[serde(default)]
    pub artifacts: Vec<TurnArtifact>,
    #[serde(default)]
    pub follow_up: Option<FollowUpPrompt>,
    #[serde(default)]
    pub elicitations: Option<ElicitationsGroup>,
    #[serde(default)]
    pub confirmation_request: Option<ToolConfirmation>,
    #[serde(default)]
    pub target_device_name: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub model_display_name: String,
    #[serde(default)]
    pub memory_saved: bool,
    #[serde(default)]
    pub segment_breaks: Vec<ResponseSegmentBreak>,
    #[serde(default)]
    pub collapsed_browsers: Vec<CollapsedBrowserBlock>,
    #[serde(default)]
    pub model_files: Vec<TurnAttachment>,
    #[serde(default)]
    pub done: bool,
}
#[derive(Debug, Clone)]
pub enum StreamEvent {
    Chunk(Box<ChatStreamChunk>),
    Done(Box<ChatStreamChunk>),
    Error(String),
}
pub(crate) fn url_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}
pub(super) const MAX_HTTP_BODY_BYTES: usize = 64 * 1024 * 1024;
pub(super) const IPC_CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
pub(super) const IPC_REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);
pub(super) fn daemon_start_hint() -> String {
    match active_profile() {
        Some(p) if !p.is_empty() => format!("gemini-remote --profile {p} serve"),
        _ => "gemini-remote serve".to_string(),
    }
}
pub(super) async fn connect_unix_with_timeout(path: &std::path::Path) -> Result<UnixStream, String> {
    let hint = daemon_start_hint();
    tokio::time::timeout(IPC_CONNECT_TIMEOUT, UnixStream::connect(path))
        .await
        .map_err(|_| {
            format!(
                "Local backend (gemini-remote) did not respond — local daemon issue, not Google ({}). Start or restart it with: {hint}",
                path.display()
            )
        })?
        .map_err(|e| {
            format!(
                "Local backend (gemini-remote) is not running — local daemon issue, not Google ({}): {e}. Start it with: {hint}",
                path.display()
            )
        })
}
pub(super) async fn send_http_request(
    method: &str,
    path: &str,
    body: Option<&[u8]>,
) -> Result<(u16, bool, Option<usize>, BufReader<UnixStream>), String> {
    let sock = socket_path();
    let stream = match connect_unix_with_timeout(&sock).await {
        Ok(s) => {
            cache_socket_path(&sock);
            s
        }
        Err(mut last_err) => {
            // Если демон только что перезапускался (или профиль ещё поднимает сокет),
            // делаем несколько коротких попыток переподключения с перепроверкой пути сокета.
            let mut connected = None;
            for delay_ms in [150u64, 300, 500, 800] {
                invalidate_socket_path();
                let fresh = resolve_socket_path();
                match connect_unix_with_timeout(&fresh).await {
                    Ok(s) => {
                        cache_socket_path(&fresh);
                        connected = Some(s);
                        break;
                    }
                    Err(e) => {
                        last_err = e;
                        tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                    }
                }
            }
            match connected {
                Some(s) => s,
                None => return Err(last_err),
            }
        }
    };
    send_http_request_over_stream(stream, method, path, body).await
}
pub(super) async fn send_http_request_for_profile(
    profile: Option<&str>,
    method: &str,
    path: &str,
    body: Option<&[u8]>,
) -> Result<(u16, bool, Option<usize>, BufReader<UnixStream>), String> {
    let sock = resolve_socket_path_for_profile(profile);
    let stream = match connect_unix_with_timeout(&sock).await {
        Ok(s) => s,
        Err(mut last_err) => {
            let mut connected = None;
            for delay_ms in [150u64, 300, 500, 800] {
                let fresh = resolve_socket_path_for_profile(profile);
                match connect_unix_with_timeout(&fresh).await {
                    Ok(s) => {
                        connected = Some(s);
                        break;
                    }
                    Err(e) => {
                        last_err = e;
                        tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                    }
                }
            }
            match connected {
                Some(s) => s,
                None => return Err(last_err),
            }
        }
    };
    send_http_request_over_stream(stream, method, path, body).await
}
pub(super) async fn send_http_request_over_stream(
    mut stream: UnixStream,
    method: &str,
    path: &str,
    body: Option<&[u8]>,
) -> Result<(u16, bool, Option<usize>, BufReader<UnixStream>), String> {

    let payload = body.unwrap_or(&[]);
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n"
    );
    if body.is_some() {
        req.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            payload.len()
        ));
    }
    req.push_str("\r\n");

    stream
        .write_all(req.as_bytes())
        .await
        .map_err(|e| format!("Failed to send request headers: {e}"))?;
    if !payload.is_empty() {
        stream
            .write_all(payload)
            .await
            .map_err(|e| format!("Failed to send request body: {e}"))?;
    }
    stream
        .flush()
        .await
        .map_err(|e| format!("Failed to flush socket: {e}"))?;

    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader
        .read_line(&mut status_line)
        .await
        .map_err(|e| format!("Failed to read response status: {e}"))?;
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("Invalid HTTP status line: {status_line}"))?;

    let mut chunked = false;
    let mut content_len = None;
    loop {
        let mut line = String::new();
        let n = reader
            .read_line(&mut line)
            .await
            .map_err(|e| format!("Failed to read response headers: {e}"))?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            let kl = k.trim().to_ascii_lowercase();
            let vl = v.trim();
            if kl == "transfer-encoding" && vl.to_ascii_lowercase().contains("chunked") {
                chunked = true;
            } else if kl == "content-length" {
                content_len = vl.parse::<usize>().ok();
            }
        }
    }

    Ok((status, chunked, content_len, reader))
}
