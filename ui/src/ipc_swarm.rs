use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

use crate::ipc::{request_json, url_encode_query};

fn null_to_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SwarmProfileEndpoint {
    #[serde(default)]
    pub profile: String,
    #[serde(default)]
    pub socket_path: String,
    #[serde(default)]
    pub online: bool,
    #[serde(default)]
    pub active_slots: usize,
    #[serde(default)]
    pub limit: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SwarmSummary {
    #[serde(default)]
    pub swarm_id: String,
    #[serde(default)]
    pub goal_title: String,
    #[serde(default)]
    pub goal_line: String,
    #[serde(default)]
    pub head_seq: usize,
    #[serde(default, alias = "total_members")]
    pub member_count: usize,
    #[serde(default, alias = "active_members")]
    pub active_count: usize,
    #[serde(default)]
    pub stopped: bool,
    #[serde(default)]
    pub updated_at: i64,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct SwarmListResponse {
    #[serde(default, deserialize_with = "null_to_default")]
    pub swarms: Vec<SwarmSummary>,
    #[serde(default, deserialize_with = "null_to_default")]
    pub profiles: Vec<SwarmProfileEndpoint>,
    #[serde(default)]
    pub total_active_slots: usize,
    #[serde(default)]
    pub total_capacity_slots: usize,
    #[serde(default)]
    pub max_per_profile: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SwarmPlanGoal {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub line: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SwarmPlanThread {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub goal: String,
    #[serde(default)]
    pub now: String,
    #[serde(default)]
    pub state: String,
    #[serde(default, deserialize_with = "null_to_default")]
    pub tasks: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SwarmPlan {
    #[serde(default)]
    pub goal: Option<SwarmPlanGoal>,
    #[serde(default, deserialize_with = "null_to_default")]
    pub tasks: BTreeMap<String, String>,
    #[serde(default, deserialize_with = "null_to_default")]
    pub threads: Vec<SwarmPlanThread>,
    #[serde(default)]
    pub stopped: bool,
    #[serde(default)]
    pub stop_reason: String,
    #[serde(default)]
    pub updated_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SwarmMember {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub profile: String,
    #[serde(default)]
    pub job_id: String,
    #[serde(default)]
    pub conversation_id: String,
    #[serde(default, deserialize_with = "null_to_default")]
    pub channels: Vec<String>,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub parked_on: String,
    #[serde(default)]
    pub parked_since_seq: usize,
    #[serde(default)]
    pub last_read_seq: usize,
    #[serde(default)]
    pub last_post_seq: usize,
    #[serde(default)]
    pub last_post_at: i64,
    #[serde(default)]
    pub wake_count: usize,
    #[serde(default)]
    pub updated_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SwarmBoardMessage {
    #[serde(default)]
    pub seq: usize,
    #[serde(default)]
    pub timestamp: i64,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub profile: String,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub text: String,
    #[serde(default, deserialize_with = "null_to_default")]
    pub mentions: Vec<String>,
    #[serde(default, deserialize_with = "null_to_default")]
    pub screenshots: Vec<SwarmScreenshotRef>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SwarmScreenshotRef {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub caption: String,
    #[serde(default)]
    pub seq: usize,
    #[serde(default)]
    pub author: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SwarmProfileSlot {
    #[serde(default)]
    pub profile: String,
    #[serde(default)]
    pub active: usize,
    #[serde(default)]
    pub limit: usize,
    #[serde(default)]
    pub online: bool,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct SwarmSnapshot {
    #[serde(default)]
    pub swarm_id: String,
    #[serde(default)]
    pub plan: SwarmPlan,
    #[serde(default)]
    pub head_seq: usize,
    #[serde(default, deserialize_with = "null_to_default")]
    pub members: Vec<SwarmMember>,
    #[serde(default, deserialize_with = "null_to_default")]
    pub messages: Vec<SwarmBoardMessage>,
    #[serde(default, deserialize_with = "null_to_default")]
    pub screenshots: Vec<SwarmScreenshotRef>,
    #[serde(default, deserialize_with = "null_to_default")]
    pub channels: Vec<String>,
    #[serde(default, deserialize_with = "null_to_default")]
    pub profile_slots: BTreeMap<String, SwarmProfileSlot>,
    #[serde(default)]
    pub total_active: usize,
    #[serde(default)]
    pub total_capacity: usize,
}

#[derive(Debug, Serialize)]
struct SwarmPostRequest {
    author: String,
    channel: String,
    text: String,
}

#[derive(Debug, Default, Deserialize)]
struct SwarmPostResponse {
    #[serde(default)]
    ok: bool,
}

#[derive(Debug, Serialize)]
struct SwarmStopRequest {
    reason: String,
}

#[derive(Debug, Default, Deserialize)]
struct SwarmStopResponse {
    #[serde(default)]
    ok: bool,
}

pub async fn list_swarms() -> Result<SwarmListResponse, String> {
    request_json("GET", "/v1/swarms", None).await
}

pub async fn get_swarm_snapshot(swarm_id: String) -> Result<SwarmSnapshot, String> {
    let encoded_id = url_encode_query(&swarm_id);
    let path = format!("/v1/swarms/{encoded_id}?since=0&limit=0");
    let mut snap: SwarmSnapshot = request_json("GET", &path, None).await?;

    // Auto-paginate if a running daemon caps each response (e.g. older 200-msg default)
    // so full long-swarm histories (#1..#head_seq) always load for Hive, Timeline, Replay & MP4.
    for _ in 0..64 {
        let Some(last_seq) = snap.messages.last().map(|m| m.seq) else {
            break;
        };
        if last_seq >= snap.head_seq {
            break;
        }
        let next_path = format!("/v1/swarms/{encoded_id}?since={last_seq}&limit=0");
        let Ok(page) = request_json::<SwarmSnapshot>("GET", &next_path, None).await else {
            break;
        };
        if page.messages.is_empty() {
            break;
        }
        let mut progressed = false;
        for msg in page.messages {
            if msg.seq > last_seq {
                snap.messages.push(msg);
                progressed = true;
            }
        }
        if page.head_seq > snap.head_seq {
            snap.head_seq = page.head_seq;
        }
        if !progressed {
            break;
        }
    }

    Ok(snap)
}

pub async fn post_swarm_message(
    swarm_id: String,
    channel: String,
    text: String,
) -> Result<String, String> {
    let path = format!("/v1/swarms/{}/post", url_encode_query(&swarm_id));
    let payload = SwarmPostRequest {
        author: "user".to_string(),
        channel,
        text,
    };
    let body = serde_json::to_vec(&payload).map_err(|e| format!("Serialize swarm post failed: {e}"))?;
    let resp: SwarmPostResponse = request_json("POST", &path, Some(&body)).await?;
    if resp.ok {
        Ok(swarm_id)
    } else {
        Err("Failed to post message to swarm board".to_string())
    }
}

#[derive(Debug, Serialize)]
struct SwarmDeleteRequest {
    delete_chats: bool,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct SwarmDeleteResponse {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub swarm_id: String,
    #[serde(default)]
    pub deleted_chats: usize,
    #[serde(default)]
    pub failed_chats: usize,
}

pub async fn stop_swarm(swarm_id: String, reason: String) -> Result<String, String> {
    let path = format!("/v1/swarms/{}/stop", url_encode_query(&swarm_id));
    let payload = SwarmStopRequest { reason };
    let body = serde_json::to_vec(&payload).map_err(|e| format!("Serialize swarm stop failed: {e}"))?;
    let resp: SwarmStopResponse = request_json("POST", &path, Some(&body)).await?;
    if resp.ok {
        Ok(swarm_id)
    } else {
        Err("Failed to stop swarm".to_string())
    }
}

pub async fn delete_swarm(
    swarm_id: String,
    delete_chats: bool,
) -> Result<SwarmDeleteResponse, String> {
    let path = format!("/v1/swarms/{}/delete", url_encode_query(&swarm_id));
    let payload = SwarmDeleteRequest { delete_chats };
    let body =
        serde_json::to_vec(&payload).map_err(|e| format!("Serialize swarm delete failed: {e}"))?;
    let resp: SwarmDeleteResponse = request_json("POST", &path, Some(&body)).await?;
    if resp.ok {
        Ok(resp)
    } else {
        Err("Failed to delete swarm".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserializes_live_go_swarm_list_and_snapshot_json() {
        let list_json = r#"{"max_per_profile":15,"profiles":[{"profile":"default","socket_path":"/tmp/a.sock","online":true,"active_slots":0,"limit":14}],"swarms":[{"swarm_id":"work-3-to-14","goal_title":"Test","goal_line":"Line","head_seq":1,"active_members":2,"total_members":3,"stopped":false,"updated_at":1797918078}],"total_active_slots":0,"total_capacity_slots":59}"#;
        let list: SwarmListResponse = serde_json::from_str(list_json).expect("list parse");
        assert_eq!(list.swarms.len(), 1);
        assert_eq!(list.swarms[0].active_count, 2);
        assert_eq!(list.swarms[0].member_count, 3);
        assert_eq!(list.swarms[0].updated_at, 1797918078);

        let snap_json = r#"{"swarm_id":"work-3-to-14","plan":{"goal":{"title":"G","line":"L"},"tasks":{"a1":"do x"},"threads":null,"stopped":false,"updated_at":1797918078},"head_seq":1,"members":[{"name":"a1","role":"QA","profile":"3","channels":["main"],"state":"working","last_post_at":1797918078,"updated_at":1797918078}],"messages":[{"seq":1,"timestamp":1797918078,"author":"a1","profile":"3","channel":"main","text":"hi","mentions":null,"screenshots":[{"path":"/tmp/a.png","caption":"shot","seq":1,"author":"a1"}]}],"screenshots":null,"channels":["main"],"profile_slots":{"3":{"profile":"3","active":1,"limit":15,"online":true}},"total_active":1,"total_capacity":59}"#;
        let snap: SwarmSnapshot = serde_json::from_str(snap_json).expect("snapshot parse");
        assert_eq!(snap.members.len(), 1);
        assert_eq!(snap.messages.len(), 1);
        assert_eq!(snap.messages[0].screenshots.len(), 1);
        assert_eq!(snap.messages[0].timestamp, 1797918078);
    }
}
