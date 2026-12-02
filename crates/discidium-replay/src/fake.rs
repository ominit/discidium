use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::{Notify, broadcast};
use tokio::task::JoinHandle;
use tokio::time::{Instant, timeout_at};

use crate::{Entry, Recording};

#[derive(Clone, Debug, PartialEq)]
pub struct ReceivedRequest {
    pub method: String,
    pub path: String,
    pub body: Option<Value>,
    pub authorization: Option<String>,
}

struct Route {
    method: String,
    path: String,
    status: u16,
    body: Value,
}

struct Shared {
    dispatches: Vec<Value>,
    heartbeat_interval: u64,
    routes: Mutex<VecDeque<Route>>,
    sent: Mutex<Vec<Value>>,
    requests: Mutex<Vec<ReceivedRequest>>,
    live: broadcast::Sender<Value>,
    changed: Notify,
    next_id: std::sync::atomic::AtomicU64,
    messages: Mutex<std::collections::HashMap<String, Value>>,
}

impl Shared {
    fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn me(&self) -> Value {
        self.dispatches
            .iter()
            .find(|dispatch| dispatch.get("t").and_then(Value::as_str) == Some("READY"))
            .and_then(|ready| ready.pointer("/d/user"))
            .cloned()
            .unwrap_or_else(|| json!({"id": "0", "username": "you"}))
    }

    fn user(&self, id: &str) -> Value {
        self.dispatches
            .iter()
            .find(|dispatch| dispatch.get("t").and_then(Value::as_str) == Some("READY"))
            .and_then(|ready| ready.pointer("/d/users"))
            .and_then(Value::as_array)
            .and_then(|users| {
                users
                    .iter()
                    .find(|user| user.get("id").and_then(Value::as_str) == Some(id))
                    .cloned()
            })
            .unwrap_or_else(|| json!({"id": id, "username": "someone"}))
    }

    fn guild_of(&self, channel: &str) -> Value {
        self.dispatches
            .iter()
            .find(|dispatch| dispatch.get("t").and_then(Value::as_str) == Some("READY"))
            .and_then(|ready| ready.pointer("/d/guilds"))
            .and_then(Value::as_array)
            .and_then(|guilds| {
                guilds.iter().find(|guild| {
                    guild
                        .get("channels")
                        .and_then(Value::as_array)
                        .is_some_and(|channels| {
                            channels.iter().any(|candidate| {
                                candidate.get("id").and_then(Value::as_str) == Some(channel)
                            })
                        })
                })
            })
            .and_then(|guild| guild.get("id").cloned())
            .unwrap_or(Value::Null)
    }

    fn next_snowflake(&self) -> u64 {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| {
                u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
            });
        (now.saturating_sub(1_420_070_400_000) << 22)
            | (self
                .next_id
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                & 0x3f_ffff)
    }

    fn remember(&self, message: &Value) {
        if let Some(id) = message.get("id").and_then(Value::as_str) {
            Self::lock(&self.messages).insert(id.to_owned(), message.clone());
        }
    }

    fn broadcast(&self, name: &str, data: Value) {
        let _ = self.live.send(json!({"op": 0, "t": name, "d": data}));
    }
}

pub struct FakeDiscord {
    addr: SocketAddr,
    shared: Arc<Shared>,
    task: JoinHandle<()>,
}

impl Drop for FakeDiscord {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl FakeDiscord {
    pub async fn start(recording: &Recording) -> std::io::Result<Self> {
        let routes = recording
            .entries
            .iter()
            .filter_map(|entry| match entry {
                Entry::Http {
                    method,
                    path,
                    status,
                    response,
                    ..
                } => Some(Route {
                    method: method.clone(),
                    path: path.clone(),
                    status: *status,
                    body: response.clone(),
                }),
                Entry::GatewayConnected { .. }
                | Entry::GatewayReceived { .. }
                | Entry::GatewaySent { .. } => None,
            })
            .collect();
        let (live, _) = broadcast::channel(256);
        let shared = Arc::new(Shared {
            dispatches: recording.dispatches().cloned().collect(),
            heartbeat_interval: 41_250,
            routes: Mutex::new(routes),
            sent: Mutex::new(Vec::new()),
            requests: Mutex::new(Vec::new()),
            live,
            changed: Notify::new(),
            next_id: std::sync::atomic::AtomicU64::new(0),
            messages: Mutex::new(known_messages(recording)),
        });
        let router = Router::new()
            .route("/gateway", get(gateway))
            .route("/gateway/", get(gateway))
            .route("/api/{*rest}", any(rest))
            .with_state(Arc::clone(&shared));
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let task = tokio::spawn(async move {
            if let Err(error) = axum::serve(listener, router).await {
                tracing::warn!(%error, "fake Discord server stopped");
            }
        });
        Ok(Self { addr, shared, task })
    }

    pub fn api_url(&self) -> String {
        format!("http://{}/api", self.addr)
    }

    pub fn gateway_url(&self) -> String {
        format!("ws://{}/gateway", self.addr)
    }

    pub fn respond(&self, method: &str, path: &str, status: u16, body: Value) {
        Shared::lock(&self.shared.routes).push_back(Route {
            method: method.to_owned(),
            path: path.to_owned(),
            status,
            body,
        });
    }

    pub fn dispatch(&self, name: &str, data: Value) {
        let _ = self
            .shared
            .live
            .send(json!({"op": 0, "t": name, "d": data}));
    }

    pub fn sent(&self) -> Vec<Value> {
        Shared::lock(&self.shared.sent).clone()
    }

    pub fn requests(&self) -> Vec<ReceivedRequest> {
        Shared::lock(&self.shared.requests).clone()
    }

    pub async fn wait_until(&self, within: Duration, mut done: impl FnMut(&Self) -> bool) -> bool {
        let deadline = Instant::now() + within;
        loop {
            let changed = self.shared.changed.notified();
            if done(self) {
                return true;
            }
            if timeout_at(deadline, changed).await.is_err() {
                return done(self);
            }
        }
    }
}

async fn rest(
    State(shared): State<Arc<Shared>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let full = uri
        .path_and_query()
        .map_or_else(|| uri.path().to_owned(), |path| path.as_str().to_owned());
    let path = strip_version(&full);
    let body: Option<Value> = (!body.is_empty())
        .then(|| {
            serde_json::from_slice(&body)
                .ok()
                .or_else(|| multipart_payload(&body))
        })
        .flatten();
    Shared::lock(&shared.requests).push(ReceivedRequest {
        method: method.as_str().to_owned(),
        path: path.clone(),
        body: body.clone(),
        authorization: headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned),
    });
    shared.changed.notify_waiters();

    let route = {
        let mut routes = Shared::lock(&shared.routes);
        let matching: Vec<usize> = routes
            .iter()
            .enumerate()
            .filter(|(_, route)| route.method == method.as_str() && route.path == path)
            .map(|(index, _)| index)
            .collect();
        match matching.as_slice() {
            [] => None,
            [only] => routes
                .get(*only)
                .map(|route| (route.status, route.body.clone())),
            [first, ..] => routes
                .remove(*first)
                .map(|route| (route.status, route.body)),
        }
    };
    let Some((status, body)) = route.or_else(|| fallback(&shared, &method, &path, body.as_ref()))
    else {
        return (
            StatusCode::NOT_FOUND,
            json!({"message": "no recorded response", "code": 0}).to_string(),
        )
            .into_response();
    };
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    if body.is_null() {
        return status.into_response();
    }
    (
        status,
        [("content-type", "application/json")],
        body.to_string(),
    )
        .into_response()
}

fn strip_version(full: &str) -> String {
    let rest = full.strip_prefix("/api").unwrap_or(full);
    let mut segments = rest.splitn(3, '/');
    let _empty = segments.next();
    match (segments.next(), segments.next()) {
        (Some(version), Some(tail)) if version.starts_with('v') => format!("/{tail}"),
        _ => rest.to_owned(),
    }
}

async fn gateway(State(shared): State<Arc<Shared>>, upgrade: WebSocketUpgrade) -> Response {
    upgrade
        .max_message_size(64 << 20)
        .on_upgrade(move |socket| session(socket, shared))
}

async fn session(mut socket: WebSocket, shared: Arc<Shared>) {
    let mut live = shared.live.subscribe();
    let mut seq: u64 = 0;
    let hello = json!({"op": 10, "d": {"heartbeat_interval": shared.heartbeat_interval}});
    if send(&mut socket, &hello).await.is_err() {
        return;
    }
    loop {
        tokio::select! {
            message = socket.recv() => {
                let Some(Ok(message)) = message else { return };
                let WsMessage::Text(text) = message else { continue };
                let Ok(payload) = serde_json::from_str::<Value>(text.as_str()) else { continue };
                let op = payload.get("op").and_then(Value::as_u64);
                Shared::lock(&shared.sent).push(payload);
                shared.changed.notify_waiters();
                let replies: Vec<Value> = match op {
                    Some(1) => vec![json!({"op": 11})],
                    Some(2) => shared.dispatches.iter().map(|dispatch| {
                        seq += 1;
                        with_seq(dispatch.clone(), seq)
                    }).collect(),
                    Some(6) => {
                        seq += 1;
                        vec![json!({"op": 0, "s": seq, "t": "RESUMED", "d": null})]
                    }
                    _ => Vec::new(),
                };
                for reply in &replies {
                    if send(&mut socket, reply).await.is_err() {
                        return;
                    }
                }
            }
            pushed = live.recv() => {
                let Ok(pushed) = pushed else { continue };
                seq += 1;
                let pushed = with_seq(pushed, seq);
                if send(&mut socket, &pushed).await.is_err() {
                    return;
                }
            }
        }
    }
}

fn with_seq(mut payload: Value, seq: u64) -> Value {
    if let Some(object) = payload.as_object_mut() {
        object.insert("s".to_owned(), json!(seq));
    }
    payload
}

async fn send(socket: &mut WebSocket, value: &Value) -> Result<(), axum::Error> {
    socket.send(WsMessage::Text(value.to_string().into())).await
}

#[cfg(test)]
mod tests;

fn fallback(
    shared: &Shared,
    method: &Method,
    path: &str,
    body: Option<&Value>,
) -> Option<(u16, Value)> {
    let route = path.split('?').next().unwrap_or_default();
    let segments: Vec<&str> = route.trim_start_matches('/').split('/').collect();
    let field = |name: &str| {
        body.and_then(|body| body.get(name))
            .cloned()
            .unwrap_or(Value::Null)
    };
    let query = |name: &str| {
        path.split_once('?')
            .map(|(_, query)| query)
            .unwrap_or_default()
            .split('&')
            .find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))
            .map(percent_decode)
    };
    match (method.as_str(), segments.as_slice()) {
        ("GET", ["guilds" | "channels", scope, "messages", "search"]) => {
            let content = query("content").unwrap_or_default().to_lowercase();
            let in_channel = segments.first() == Some(&"channels");
            let mut hits: Vec<Value> = Shared::lock(&shared.messages)
                .values()
                .filter(|message| {
                    let text = message
                        .get("content")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let channel = message.get("channel_id").and_then(Value::as_str);
                    text.to_lowercase().contains(&content)
                        && (!in_channel || channel == Some(*scope))
                })
                .cloned()
                .collect();
            hits.sort_by_key(|message| {
                std::cmp::Reverse(
                    message
                        .get("id")
                        .and_then(Value::as_str)
                        .and_then(|id| id.parse::<u64>().ok()),
                )
            });
            let groups: Vec<Value> = hits.into_iter().map(|hit| json!([hit])).collect();
            Some((
                200,
                json!({"total_results": groups.len(), "messages": groups}),
            ))
        }
        ("POST", ["channels", _, "typing"]) => Some((204, Value::Null)),

        ("POST", ["users", "@me", "channels"]) => {
            let recipient = field("recipient_id")
                .as_str()
                .map(str::to_owned)
                .or_else(|| {
                    field("recipients")
                        .get(0)
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })?;
            let existing = shared
                .dispatches
                .iter()
                .find(|dispatch| dispatch.get("t").and_then(Value::as_str) == Some("READY"))
                .and_then(|ready| ready.pointer("/d/private_channels"))
                .and_then(Value::as_array)
                .and_then(|channels| {
                    channels
                        .iter()
                        .find(|channel| {
                            channel.get("type") == Some(&json!(1))
                                && channel.get("recipient_ids") == Some(&json!([recipient]))
                        })
                        .cloned()
                });
            let channel = existing.unwrap_or_else(|| {
                json!({
                    "id": shared.next_snowflake().to_string(),
                    "type": 1,
                    "recipients": [{"id": recipient, "username": "someone"}],
                })
            });
            Some((200, channel))
        }
        ("POST", ["channels", _, "messages", _, "ack"]) => Some((200, json!({"token": null}))),
        ("GET", ["channels", channel, "messages"]) => {
            let Some(around) = query("around").and_then(|id| id.parse::<u64>().ok()) else {
                return Some((200, json!([])));
            };
            let mut near: Vec<(u64, Value)> = Shared::lock(&shared.messages)
                .values()
                .filter(|message| {
                    message.get("channel_id").and_then(Value::as_str) == Some(*channel)
                })
                .filter_map(|message| {
                    let id = message.get("id")?.as_str()?.parse::<u64>().ok()?;
                    Some((id, message.clone()))
                })
                .collect();
            near.sort_by_key(|(id, _)| std::cmp::Reverse(id.abs_diff(around)));
            near.reverse();
            near.truncate(50);
            near.sort_by_key(|(id, _)| std::cmp::Reverse(*id));
            Some((
                200,
                Value::Array(near.into_iter().map(|(_, message)| message).collect()),
            ))
        }

        ("GET", ["channels", _, "pins"]) => Some((200, json!([]))),

        ("POST", ["channels", channel, "messages"]) => {
            let mut message = json!({
                "id": shared.next_snowflake().to_string(),
                "channel_id": channel,
                "author": shared.me(),
                "content": field("content"),
                "nonce": field("nonce"),
                "attachments": field("attachments").as_array().cloned().unwrap_or_default(),
                "timestamp": now_iso(),
                "type": 0,
            });
            if let Some(replied) = field("message_reference")
                .get("message_id")
                .and_then(Value::as_str)
                .and_then(|id| Shared::lock(&shared.messages).get(id).cloned())
                && let Some(object) = message.as_object_mut()
            {
                object.insert("referenced_message".to_owned(), replied);
                object.insert("type".to_owned(), json!(19));
            }
            shared.remember(&message);
            shared.broadcast("MESSAGE_CREATE", message.clone());
            Some((200, message))
        }
        ("PATCH", ["channels", _, "messages", id]) => {
            let mut message = Shared::lock(&shared.messages).get(*id).cloned()?;
            if let Some(object) = message.as_object_mut() {
                object.insert("content".to_owned(), field("content"));
                object.insert("edited_timestamp".to_owned(), json!(now_iso()));
            }
            shared.remember(&message);
            shared.broadcast("MESSAGE_UPDATE", message.clone());
            Some((200, message))
        }
        (
            verb @ ("PUT" | "DELETE"),
            [
                "channels",
                channel,
                "messages",
                id,
                "reactions",
                emoji,
                "@me",
            ],
        ) => {
            let emoji = percent_decode(emoji);
            let emoji = match emoji.split_once(':') {
                Some((name, emoji_id)) => json!({"name": name, "id": emoji_id}),
                None => json!({"name": emoji, "id": null}),
            };
            let user_id = shared.me().get("id").cloned().unwrap_or(Value::Null);
            shared.broadcast(
                if verb == "PUT" { "MESSAGE_REACTION_ADD" } else { "MESSAGE_REACTION_REMOVE" },
                json!({"channel_id": channel, "message_id": id, "user_id": user_id, "emoji": emoji}),
            );
            Some((204, Value::Null))
        }
        ("PATCH", ["users", "@me", "guilds", _, "settings"]) => Some((200, json!({}))),
        ("PATCH", ["users", "@me", "settings-proto", _]) => {
            Some((200, json!({"settings": field("settings")})))
        }

        ("POST", ["read-states", "ack-bulk"]) => Some((204, Value::Null)),
        ("POST", ["invites", code]) => {
            let guild = shared.next_snowflake().to_string();
            let channel = shared.next_snowflake().to_string();
            shared.broadcast(
                "GUILD_CREATE",
                json!({
                    "id": guild,
                    "name": format!("Invite {code}"),
                    "channels": [{"id": channel, "type": 0, "name": "welcome", "position": 0}],
                }),
            );
            Some((200, json!({"code": code, "guild": {"id": guild}})))
        }
        ("PUT", ["channels", thread, "thread-members", "@me"]) => {
            let me = shared.me().get("id").cloned().unwrap_or(Value::Null);
            shared.broadcast("THREAD_MEMBER_UPDATE", json!({"id": thread, "user_id": me}));
            Some((204, Value::Null))
        }
        ("POST", ["channels", channel, "messages", _, "threads"]) => {
            let thread = json!({
                "id": shared.next_snowflake().to_string(),
                "type": 11,
                "parent_id": channel,
                "guild_id": shared.guild_of(channel),
                "name": field("name"),
                "owner_id": shared.me().get("id").cloned().unwrap_or(Value::Null),
                "thread_metadata": {"archived": false, "locked": false},
            });
            Some((201, thread))
        }
        ("DELETE", ["users", "@me", "guilds", id]) => {
            shared.broadcast("GUILD_DELETE", json!({"id": id}));
            Some((204, Value::Null))
        }
        ("PUT", ["users", "@me", "relationships", id]) => {
            shared.broadcast(
                "RELATIONSHIP_ADD",
                json!({"id": id, "type": 1, "user": shared.user(id)}),
            );
            Some((204, Value::Null))
        }
        ("DELETE", ["users", "@me", "relationships", id]) => {
            shared.broadcast("RELATIONSHIP_REMOVE", json!({"id": id, "type": 0}));
            Some((204, Value::Null))
        }
        ("DELETE", ["channels", channel, "messages", id]) => {
            Shared::lock(&shared.messages).remove(*id);
            shared.broadcast("MESSAGE_DELETE", json!({"id": id, "channel_id": channel}));
            Some((204, Value::Null))
        }
        _ => None,
    }
}

fn now_iso() -> String {
    "2026-12-01T00:00:00.000000+00:00".to_owned()
}

fn known_messages(recording: &Recording) -> std::collections::HashMap<String, Value> {
    recording
        .entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Http { response, .. } => response.as_array(),
            Entry::GatewayConnected { .. }
            | Entry::GatewayReceived { .. }
            | Entry::GatewaySent { .. } => None,
        })
        .flatten()
        .filter_map(|message| {
            let id = message.get("id")?.as_str()?;
            message.get("author")?;
            Some((id.to_owned(), message.clone()))
        })
        .collect()
}

fn percent_decode(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        if byte == b'%'
            && let Some(hex) = tail.get(..2)
            && let Ok(hex) = std::str::from_utf8(hex)
            && let Ok(decoded) = u8::from_str_radix(hex, 16)
        {
            bytes.push(decoded);
            rest = tail.get(2..).unwrap_or_default();
            continue;
        }
        bytes.push(byte);
        rest = tail;
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn multipart_payload(raw: &[u8]) -> Option<Value> {
    let text = String::from_utf8_lossy(raw);
    let start = text.find("name=\"payload_json\"")?;
    let after = text.get(start..)?;
    let json_start = after.find("\r\n\r\n")? + 4;
    let json = after.get(json_start..)?;
    let json = json.get(..json.find("\r\n--")?)?;
    let mut payload: Value = serde_json::from_str(json).ok()?;
    let attachments: Vec<Value> = text
        .match_indices("filename=\"")
        .filter_map(|(index, marker)| {
            let rest = text.get(index + marker.len()..)?;
            let name = rest.get(..rest.find('"')?)?;
            Some(json!({
                "id": format!("{}", index),
                "filename": name,
                "url": format!("https://cdn.example/{name}"),
                "size": 0,
            }))
        })
        .collect();
    if let Some(object) = payload.as_object_mut() {
        object.insert("attachments".to_owned(), Value::Array(attachments));
    }
    Some(payload)
}
