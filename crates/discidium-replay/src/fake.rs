use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::{Notify, broadcast};
use tokio::task::JoinHandle;
use tokio::time::{Instant, timeout_at};

use crate::{Entry, FakeCamera, FakeVoice, Recording};

mod streams;

mod people;
mod pictures;

#[derive(Clone, Debug, PartialEq)]
pub struct ReceivedRequest {
    pub method: String,
    pub path: String,
    pub body: Option<Value>,
    pub authorization: Option<String>,
    pub headers: HeaderMap,
}

struct Route {
    method: String,
    path: String,
    status: u16,
    body: Value,
}

struct Shared {
    addr: SocketAddr,
    dispatches: Vec<Value>,
    heartbeat_interval: u64,
    routes: Mutex<VecDeque<Route>>,
    sent: Mutex<Vec<Value>>,
    requests: Mutex<Vec<ReceivedRequest>>,
    live: broadcast::Sender<Value>,
    changed: Notify,
    next_id: std::sync::atomic::AtomicU64,
    messages: Mutex<std::collections::HashMap<String, Value>>,
    votes: Mutex<std::collections::HashMap<String, Vec<Value>>>,
    settings: Mutex<std::collections::HashMap<String, Value>>,
    voice: FakeVoice,
    voice_channel: Mutex<Value>,
    calls: Mutex<std::collections::BTreeMap<String, calls::Call>>,
    cameras: Mutex<Vec<FakeCamera>>,
    servers: Mutex<servers::Servers>,
    held_joins: Mutex<Option<Vec<Value>>>,
    streams: streams::Streams,
    stored: Mutex<std::collections::HashMap<String, Bytes>>,
    channels: Mutex<std::collections::HashMap<String, Value>>,
}

impl Shared {
    fn ready(&self, pointer: &str) -> Option<&Value> {
        self.dispatches
            .iter()
            .find(|dispatch| dispatch.get("t").and_then(Value::as_str) == Some("READY"))?
            .pointer(pointer)
    }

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

    fn recorded_votes(&self, message: &str) -> Vec<Value> {
        Self::lock(&self.messages)
            .get(message)
            .and_then(|message| message.pointer("/poll/results/answer_counts"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|count| count.get("me_voted") == Some(&Value::Bool(true)))
            .filter_map(|count| count.get("id").cloned())
            .collect()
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

    fn change_voice(&self, wanted: &Value) -> Vec<Value> {
        let find = |name: &str| wanted.get(name).cloned().unwrap_or_default();
        let ready = self
            .dispatches
            .iter()
            .find(|dispatch| dispatch.get("t").and_then(Value::as_str) == Some("READY"));
        let session = ready.and_then(|ready| ready.pointer("/d/session_id"));
        let channel = find("channel_id");
        let before = std::mem::replace(&mut *Self::lock(&self.voice_channel), channel.clone());
        let state = json!({
            "guild_id": find("guild_id"), "channel_id": channel, "session_id": session,
            "user_id": self.me().get("id"), "self_mute": find("self_mute"),
            "self_deaf": find("self_deaf"), "mute": false, "deaf": false,
        });
        let me = self.me();
        let me = me.get("id").and_then(Value::as_str).unwrap_or_default();
        let private = |channel: &Value| {
            let channel = channel.as_str()?;
            self.guild_of(channel).is_null().then(|| channel.to_owned())
        };
        let mut events = private(&before)
            .filter(|_| before != channel)
            .map(|left| self.leave_call(&left, me))
            .unwrap_or_default();
        match private(&channel) {
            Some(joined) => events.extend(self.join_call(&joined, &state)),
            None if events.is_empty() || !channel.is_null() => {
                events.push(json!({"op": 0, "t": "VOICE_STATE_UPDATE", "d": state}));
            }
            None => {}
        }
        if channel != before {
            self.turn_cameras_on(&channel);
        }
        if !channel.is_null() && channel != before {
            let answer = json!({"op": 0, "t": "VOICE_SERVER_UPDATE", "d": {
                "guild_id": find("guild_id"), "channel_id": private(&channel),
                "token": "voice", "endpoint": self.voice.url(),
            }});
            match Self::lock(&self.held_joins).as_mut() {
                Some(held) => held.push(answer),
                None => events.push(answer),
            }
        }
        events
    }

    fn turn_cameras_on(&self, channel: &Value) {
        let private = self.people_in_call(channel);
        let ready = self
            .dispatches
            .iter()
            .find(|dispatch| dispatch.get("t").and_then(Value::as_str) == Some("READY"));
        let people = ready
            .and_then(|ready| ready.pointer("/d/guilds"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|guild| guild.get("voice_states")?.as_array())
            .flatten()
            .chain(&private)
            .filter(|state| state.get("channel_id") == Some(channel))
            .filter(|state| state.get("self_video") == Some(&Value::Bool(true)));
        let id = |value: Option<&Value>| value?.as_str()?.parse::<u64>().ok();
        let cameras = people.filter_map(|state| {
            let camera = self
                .voice
                .camera(id(state.get("user_id"))?, id(Some(channel))?);
            let (columns, rows) = streams::PICTURE;
            camera.show(columns, rows);
            Some(camera)
        });
        *Self::lock(&self.cameras) = cameras.collect();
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
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let shared = Arc::new(Shared {
            addr,
            dispatches: recording.dispatches().cloned().collect(),
            heartbeat_interval: 41_250,
            routes: Mutex::new(routes),
            sent: Mutex::new(Vec::new()),
            requests: Mutex::new(Vec::new()),
            live,
            changed: Notify::new(),
            next_id: std::sync::atomic::AtomicU64::new(0),
            messages: Mutex::new(known_messages(recording)),
            votes: Mutex::default(),
            settings: Mutex::default(),
            voice: FakeVoice::start().await?,
            voice_channel: Mutex::default(),
            calls: Mutex::default(),
            servers: Mutex::default(),
            cameras: Mutex::default(),
            held_joins: Mutex::default(),
            streams: streams::Streams::start().await?,
            stored: Mutex::default(),
            channels: Mutex::default(),
        });
        let router = Router::new()
            .route("/gateway", get(gateway))
            .route("/gateway/", get(gateway))
            .route("/pictures/{*path}", get(picture))
            .route("/api/{*rest}", any(rest))
            .with_state(Arc::clone(&shared));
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

    pub fn pictures_url(&self) -> String {
        format!("http://{}/pictures", self.addr)
    }

    pub fn respond(&self, method: &str, path: &str, status: u16, body: Value) {
        Shared::lock(&self.shared.routes).push_back(Route {
            method: method.to_owned(),
            path: path.to_owned(),
            status,
            body,
        });
    }

    pub fn store(&self, name: &str, bytes: Vec<u8>) -> String {
        Shared::lock(&self.shared.stored).insert(name.to_owned(), bytes.into());
        format!("{}/files/{name}", self.api_url())
    }

    pub fn dispatch(&self, name: &str, data: Value) {
        if let ("CHANNEL_CREATE", Some(id)) = (name, data.get("id").and_then(Value::as_str)) {
            Shared::lock(&self.shared.channels).insert(id.to_owned(), data.clone());
        }
        let _ = self
            .shared
            .live
            .send(json!({"op": 0, "t": name, "d": data}));
    }

    pub fn hold_joins(&self) {
        *Shared::lock(&self.shared.held_joins) = Some(Vec::new());
    }

    pub fn release_joins(&self) {
        let held = Shared::lock(&self.shared.held_joins).take();
        for answer in held.into_iter().flatten() {
            let _ = self.shared.live.send(answer);
        }
    }

    pub fn refuse_streams(&self, reason: Option<&str>) {
        self.shared.streams.refuse(reason);
    }

    pub fn stream_voice(&self) -> &FakeVoice {
        self.shared.streams.voice()
    }

    pub fn call_voice(&self) -> &FakeVoice {
        &self.shared.voice
    }

    pub fn connections(&self) -> usize {
        self.shared.live.receiver_count()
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
    if let Some(name) = path
        .strip_prefix("/stored/")
        .filter(|_| method == Method::PUT)
    {
        Shared::lock(&shared.stored).insert(name.to_owned(), body.clone());
    }
    if let Some(name) = path.strip_prefix("/files/")
        && let Some(bytes) = Shared::lock(&shared.stored).get(name).cloned()
    {
        return bytes.into_response();
    }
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
        headers: headers.clone(),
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
    let Some((status, body)) =
        route.or_else(|| fallback(&shared, &method, &path, body.as_ref(), &headers))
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

async fn picture(Path(path): Path<String>) -> Response {
    ([("content-type", "image/svg+xml")], pictures::draw(&path)).into_response()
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
                let data = payload.get("d").cloned().unwrap_or_default();
                Shared::lock(&shared.sent).push(payload);
                shared.changed.notify_waiters();
                let replies: Vec<Value> = match op {
                    Some(1 | 40) => vec![json!({"op": 11})],
                    Some(2) => shared.dispatches.iter()
                        .map(|dispatch| greeting(dispatch, data.get("intents").is_some()))
                        .chain(shared.ongoing_calls(None))
                        .map(|dispatch| {
                        seq += 1;
                        with_seq(dispatch, seq)
                    }).collect(),
                    Some(13) => shared.ongoing_calls(data.get("channel_id").and_then(Value::as_str)).into_iter().map(|event| {
                        seq += 1;
                        with_seq(event, seq)
                    }).collect(),
                    Some(4) => shared.change_voice(&data).into_iter().map(|event| {
                        seq += 1;
                        with_seq(event, seq)
                    }).collect(),
                    Some(op @ (19 | 20)) => {
                        shared.streams.answer(op, &data).into_iter().map(|event| {
                            seq += 1;
                            with_seq(event, seq)
                        }).collect()
                    }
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

fn greeting(dispatch: &Value, bot: bool) -> Value {
    let mut dispatch = dispatch.clone();
    if bot
        && dispatch.get("t").and_then(Value::as_str) == Some("READY")
        && let Some(user) = dispatch
            .pointer_mut("/d/user")
            .and_then(Value::as_object_mut)
    {
        user.insert("bot".to_owned(), json!(true));
    }
    dispatch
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

mod calls;
mod polls;
mod profile;
mod servers;
mod settings;
#[cfg(test)]
mod tests;

fn fallback(
    shared: &Shared,
    method: &Method,
    path: &str,
    body: Option<&Value>,
    headers: &HeaderMap,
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
    let asked = servers::Asked {
        method: method.as_str(),
        segments: segments.as_slice(),
        body,
        reason: headers
            .get("x-audit-log-reason")
            .and_then(|reason| reason.to_str().ok())
            .map(percent_decode),
    };
    if let Some(answer) = servers::answer(shared, &asked) {
        return Some(answer);
    }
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
        ("GET", ["channels", _, "call"]) => Some((200, json!({"ringable": true}))),
        ("POST", ["channels", channel, "call", "ring"]) => {
            let me = shared.me().get("id").and_then(Value::as_str)?.to_owned();
            shared
                .ring(channel, &me, &field("recipients"))
                .then_some((204, Value::Null))
        }
        ("POST", ["channels", channel, "call", "stop-ringing"]) => shared
            .stop_ringing(channel, &field("recipients"))
            .then_some((204, Value::Null)),

        ("POST", ["users", "@me", "channels"]) => {
            let recipients = field("recipients").as_array().cloned().unwrap_or_default();
            if recipients.len() > 1 {
                let users: Vec<Value> = recipients
                    .iter()
                    .filter_map(|id| Some(shared.user(id.as_str()?)))
                    .collect();
                return Some((
                    200,
                    json!({
                        "id": shared.next_snowflake().to_string(),
                        "type": 3,
                        "recipients": users,
                    }),
                ));
            }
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
        ("GET", ["sticker-packs"]) => Some((200, demo_sticker_packs())),
        ("GET", ["gifs", "trending"]) => Some((
            200,
            json!({"categories": [{"name": "cats"}, {"name": "thank you"}], "gifs": []}),
        )),
        ("GET", ["gifs", "trending-gifs" | "search"]) => Some((200, demo_gifs())),
        ("POST", ["gifs", "select"]) => Some((204, Value::Null)),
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

        ("GET", ["channels", _, "messages", "pins"]) => {
            Some((200, json!({"items": [], "has_more": false})))
        }
        (verb @ ("PUT" | "DELETE"), ["channels", channel, "messages", "pins", id]) => {
            let mut message = Shared::lock(&shared.messages).get(*id).cloned()?;
            if let Some(object) = message.as_object_mut() {
                object.insert("pinned".to_owned(), json!(verb == "PUT"));
            }
            shared.remember(&message);
            shared.broadcast("MESSAGE_UPDATE", message);
            shared.broadcast("CHANNEL_PINS_UPDATE", json!({"channel_id": channel}));
            Some((204, Value::Null))
        }
        ("POST", ["channels", _, "polls", id, "expire"]) => {
            let message = polls::ended(Shared::lock(&shared.messages).get(*id).cloned()?)?;
            shared.remember(&message);
            shared.broadcast("MESSAGE_UPDATE", message.clone());
            Some((200, message))
        }
        ("PUT", ["channels", channel, "polls", id, "answers", "@me"]) => {
            let me = shared.me().get("id").cloned().unwrap_or(Value::Null);
            let chosen = field("answer_ids").as_array().cloned().unwrap_or_default();
            let before = Shared::lock(&shared.votes)
                .insert((*id).to_owned(), chosen.clone())
                .unwrap_or_else(|| shared.recorded_votes(id));
            let vote = |answer: &Value| {
                json!({
                    "user_id": me, "channel_id": channel, "message_id": id, "answer_id": answer,
                })
            };
            for answer in before.iter().filter(|answer| !chosen.contains(answer)) {
                shared.broadcast("MESSAGE_POLL_VOTE_REMOVE", vote(answer));
            }
            for answer in chosen.iter().filter(|answer| !before.contains(answer)) {
                shared.broadcast("MESSAGE_POLL_VOTE_ADD", vote(answer));
            }
            Some((204, Value::Null))
        }
        ("GET", ["guilds", _, "application-command-index"]) => Some((200, demo_commands())),
        ("GET", [.., "application-command-index"]) => {
            Some((200, json!({"applications": [], "application_commands": []})))
        }
        ("POST", ["interactions"]) => {
            interaction(shared, body?);
            Some((204, Value::Null))
        }
        ("POST", ["channels", _, "attachments"]) => {
            let files = field("files").as_array().cloned().unwrap_or_default();
            let attachments: Vec<Value> = files
                .iter()
                .map(|file| {
                    let name = file
                        .get("filename")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let stored = format!("{}/{name}", shared.next_snowflake());
                    json!({
                        "id": file.get("id"),
                        "upload_url": format!("http://{}/api/stored/{stored}", shared.addr),
                        "upload_filename": stored,
                    })
                })
                .collect();
            Some((200, json!({ "attachments": attachments })))
        }
        ("PUT", ["stored", _, _]) => Some((200, Value::Null)),

        ("POST", ["channels", channel, "messages"]) => {
            let mut message = json!({
                "id": shared.next_snowflake().to_string(),
                "channel_id": channel,
                "author": shared.me(),
                "content": field("content"),
                "flags": field("flags"),
                "nonce": field("nonce"),
                "attachments": sent_attachments(shared, &field("attachments")),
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
            if let (Some(poll), Some(object)) = (
                body.and_then(|body| body.get("poll")),
                message.as_object_mut(),
            ) {
                object.insert("poll".to_owned(), polls::posted(poll));
            }
            if let Some(id) = field("sticker_ids").get(0)
                && let Some(object) = message.as_object_mut()
            {
                object.insert(
                    "sticker_items".to_owned(),
                    json!([{"id": id, "name": "sticker", "format_type": 1}]),
                );
            }
            shared.remember(&message);
            shared.broadcast("MESSAGE_CREATE", message.clone());
            if matches!(field("content").as_str(), Some("call me" | "video call me"))
                && let Some(caller) = shared.recipients(channel).first()
            {
                shared.call_from(caller, channel, field("content") == "video call me");
            }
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
            ]
            | [
                "channels",
                channel,
                "messages",
                id,
                "reactions",
                emoji,
                _,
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
        ("PATCH", ["channels", id]) => {
            let known = Shared::lock(&shared.channels).get(*id).cloned()?;
            let mut group = profile::changed(known, body);
            if let (Some(owner), Some(group)) = (
                body.and_then(|body| body.get("owner")),
                group.as_object_mut(),
            ) {
                group.insert("owner_id".to_owned(), owner.clone());
            }
            Shared::lock(&shared.channels).insert((*id).to_owned(), group.clone());
            shared.broadcast("CHANNEL_UPDATE", group.clone());
            Some((200, group))
        }
        (verb @ ("PUT" | "DELETE"), ["channels", id, "recipients", user]) => {
            let event = if verb == "PUT" {
                "CHANNEL_RECIPIENT_ADD"
            } else {
                "CHANNEL_RECIPIENT_REMOVE"
            };
            if let Some(people) = Shared::lock(&shared.channels)
                .get_mut(*id)
                .and_then(|group| group.get_mut("recipients")?.as_array_mut())
            {
                people.retain(|known| known.get("id").and_then(Value::as_str) != Some(*user));
                if verb == "PUT" {
                    people.push(shared.user(user));
                }
            }
            shared.broadcast(event, json!({"channel_id": id, "user": shared.user(user)}));
            Some((204, Value::Null))
        }
        ("GET", ["users", "@me", "notes", _]) => {
            Some((404, json!({"message": "Unknown User", "code": 10013})))
        }
        ("PUT", ["users", "@me", "notes", user]) => {
            let note = json!({"id": user, "note": field("note")});
            shared.broadcast("USER_NOTE_UPDATE", note);
            Some((204, Value::Null))
        }
        ("PATCH", ["users", "@me"]) => {
            let me = profile::changed(shared.me(), body);
            shared.broadcast("USER_UPDATE", me.clone());
            Some((200, me))
        }
        ("PATCH", ["users", "@me", "profile"] | ["guilds", _, "profile" | "members", "@me"]) => {
            Some((200, profile::changed(json!({}), body)))
        }
        ("PATCH", ["users", "@me", "guilds", "settings"]) => Some((200, json!({}))),
        ("GET", ["users", "@me", "settings-proto", kind]) => {
            let saved = Shared::lock(&shared.settings).get(*kind).cloned();
            Some((200, json!({"settings": saved.unwrap_or_else(|| json!(""))})))
        }
        ("PATCH", ["users", "@me", "settings-proto", kind]) => {
            let mut settings = Shared::lock(&shared.settings);
            let saved = settings.get(*kind).cloned().unwrap_or_else(|| json!(""));
            let based_on = field("required_data_version").as_u64();
            let (saved, reply) = settings::save(&saved, &field("settings"), based_on)?;
            settings.insert((*kind).to_owned(), saved);
            drop(settings);
            Some((200, reply))
        }

        ("POST", ["read-states", "ack-bulk"]) => Some((204, Value::Null)),
        ("GET", ["users", "@me", "mentions"]) => {
            let me = format!("<@{}>", shared.me().get("id").and_then(Value::as_str)?);
            let mut found: Vec<Value> = Shared::lock(&shared.messages)
                .values()
                .filter(|message| {
                    let content = message.get("content").and_then(Value::as_str);
                    content.is_some_and(|content| content.contains(&me))
                })
                .cloned()
                .collect();
            found.sort_by_key(|message| {
                let id = message.get("id").and_then(Value::as_str);
                std::cmp::Reverse(id.and_then(|id| id.parse::<u64>().ok()))
            });
            Some((200, Value::Array(found)))
        }
        ("GET", ["users", id, "profile"]) => {
            let servers: Vec<Value> = shared
                .ready("/d/guilds")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|guild| guild.get("id").cloned())
                .collect();
            let here = query("guild_id");
            Some((
                200,
                people::profile(id, |id| shared.user(id), &servers, here.as_deref()),
            ))
        }
        ("GET", ["users", id]) if *id != "@me" => Some((200, people::user(id, shared.user(id)))),
        ("GET", ["invites", code]) => Some((
            200,
            json!({
                "code": code,
                "guild": {"id": "7000", "name": format!("Invite {code}")},
                "channel": {"id": "7001", "type": 0},
            }),
        )),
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
        ("POST" | "PUT", ["channels", thread, "thread-members", "@me"]) => {
            let me = shared.me().get("id").cloned().unwrap_or(Value::Null);
            shared.broadcast("THREAD_MEMBER_UPDATE", json!({"id": thread, "user_id": me}));
            Some((204, Value::Null))
        }
        ("POST", ["channels", channel, "messages", message, "threads"]) => {
            let thread = json!({
                "id": message,
                "type": 11,
                "parent_id": channel,
                "guild_id": shared.guild_of(channel),
                "name": field("name"),
                "owner_id": shared.me().get("id").cloned().unwrap_or(Value::Null),
                "message_count": 0,
                "thread_metadata": {"archived": false, "locked": false},
            });
            shared.broadcast("THREAD_CREATE", thread.clone());
            Some((201, thread))
        }
        ("DELETE", ["users", "@me", "guilds", id]) => {
            shared.broadcast("GUILD_DELETE", json!({"id": id}));
            Some((204, Value::Null))
        }
        ("POST", ["users", "@me", "relationships"]) => {
            let id = shared.next_snowflake().to_string();
            shared.broadcast(
                "RELATIONSHIP_ADD",
                json!({
                    "id": id,
                    "type": 4,
                    "user": {"id": id, "username": field("username")},
                }),
            );
            Some((204, Value::Null))
        }
        ("PUT", ["users", "@me", "relationships", id]) => {
            let kind = field("type").as_u64().unwrap_or(1);
            shared.broadcast(
                "RELATIONSHIP_ADD",
                json!({"id": id, "type": kind, "user": shared.user(id)}),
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

fn demo_gifs() -> Value {
    let gif = |id: &str, title: &str, width: u32, height: u32| {
        json!({
            "id": id,
            "title": title,
            "url": format!("https://example.com/gifs/{id}"),
            "src": format!("https://example.com/gifs/{id}.webm"),
            "gif_src": format!("https://example.com/gifs/{id}.gif"),
            "width": width,
            "height": height,
        })
    };
    json!([
        gif("1", "Cat typing", 320, 240),
        gif("2", "Slow clap", 240, 320),
        gif("3", "Crab dance", 320, 180),
        gif("4", "High five", 300, 300),
    ])
}

fn demo_sticker_packs() -> Value {
    let sticker = |id: &str, name: &str, tags: &str, format: u8| json!({"id": id, "name": name, "tags": tags, "type": 1, "format_type": format, "description": name});
    json!({"sticker_packs": [
        {
            "id": "7300", "name": "Hello pack", "sku_id": "1", "cover_sticker_id": "7301",
            "description": "Say hello",
            "stickers": [
                sticker("7301", "Hi there", "wave, hello", 2),
                sticker("7302", "Good night", "sleep, bye", 3),
                sticker("7303", "Party", "celebrate", 1),
            ],
        },
        {
            "id": "7400", "name": "Moods", "sku_id": "2", "description": "How it feels",
            "stickers": [sticker("7401", "Grumpy", "angry", 1)],
        },
    ]})
}

fn demo_commands() -> Value {
    json!({
        "applications": [{"id": "1004", "name": "helperbot"}],
        "application_commands": [
            {
                "id": "9001", "application_id": "1004", "version": "1", "type": 1,
                "name": "roll", "description": "Roll some dice",
                "options": [
                    {"type": 4, "name": "sides", "description": "Sides on each die", "required": true},
                    {"type": 5, "name": "secret", "description": "Show only you the result"},
                ],
            },
            {
                "id": "9002", "application_id": "1004", "version": "1", "type": 1,
                "name": "feedback", "description": "Send feedback to the server team",
            },
        ],
    })
}

fn interaction(shared: &Shared, sent: &Value) {
    let channel = sent.get("channel_id").cloned().unwrap_or(Value::Null);
    let command = sent.pointer("/data/name").and_then(Value::as_str);
    let kind = sent.get("type").and_then(Value::as_u64);
    if command == Some("feedback") {
        let form = json!({
            "id": shared.next_snowflake().to_string(),
            "channel_id": channel,
            "custom_id": "feedback",
            "title": "Send feedback",
            "nonce": sent.get("nonce"),
            "application": {"id": "1004", "name": "helperbot"},
            "components": [{"type": 1, "components": [{
                "type": 4, "custom_id": "text", "label": "What should we know?", "style": 2,
            }]}],
        });
        shared.broadcast("INTERACTION_MODAL_CREATE", form);
        return;
    }
    let content = match (kind, command) {
        (Some(2), Some("roll")) => {
            let sides = sent.pointer("/data/options/0/value").cloned();
            format!(
                "You rolled a die with {} sides.",
                sides.unwrap_or(Value::Null)
            )
        }
        (Some(5), _) => "Thanks, the team will read it.".to_owned(),
        _ => return,
    };
    let private = sent.pointer("/data/options/1/value") == Some(&Value::Bool(true));
    let mut message = json!({
        "id": shared.next_snowflake().to_string(),
        "channel_id": channel,
        "type": 20,
        "author": shared.user("1004"),
        "application_id": "1004",
        "content": content,
        "timestamp": now_iso(),
        "flags": if private { 64 } else { 0 },
    });
    if let (Some(name), Some(message)) = (command, message.as_object_mut()) {
        message.insert(
            "interaction".to_owned(),
            json!({"id": "1", "type": 2, "name": name, "user": shared.me()}),
        );
    }
    shared.broadcast("MESSAGE_CREATE", message);
}

fn content_type(file: &Value) -> Option<&'static str> {
    let name = file.get("filename").and_then(Value::as_str)?;
    match name.rsplit_once('.')?.1 {
        "ogg" => Some("audio/ogg"),
        "wav" => Some("audio/wav"),
        _ => None,
    }
}

fn sent_attachments(shared: &Shared, sent: &Value) -> Vec<Value> {
    sent.as_array()
        .into_iter()
        .flatten()
        .map(
            |file| match file.get("uploaded_filename").and_then(Value::as_str) {
                Some(stored) => json!({
                    "id": file.get("id"),
                    "filename": file.get("filename"),
                    "url": format!("http://{}/api/files/{stored}", shared.addr),
                    "size": Shared::lock(&shared.stored)
                        .get(stored)
                        .map_or(0, Bytes::len),
                    "content_type": content_type(file),
                    "duration_secs": file.get("duration_secs"),
                    "waveform": file.get("waveform"),
                }),
                None => file.clone(),
            },
        )
        .collect()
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
    let mut described = payload
        .get("attachments")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter();
    let attachments: Vec<Value> = text
        .match_indices("filename=\"")
        .filter_map(|(index, marker)| {
            let rest = text.get(index + marker.len()..)?;
            let name = rest.get(..rest.find('"')?)?;
            let mut file = described.next().unwrap_or_else(|| json!({}));
            let fields = file.as_object_mut()?;
            fields.insert("id".to_owned(), json!(index.to_string()));
            fields.insert("filename".to_owned(), json!(name));
            fields.insert(
                "url".to_owned(),
                json!(format!("https://cdn.example/{name}")),
            );
            fields.insert("size".to_owned(), json!(0));
            Some(file)
        })
        .collect();
    if let Some(object) = payload.as_object_mut() {
        object.insert("attachments".to_owned(), Value::Array(attachments));
    }
    Some(payload)
}
