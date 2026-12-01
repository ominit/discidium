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
}

impl Shared {
    fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(PoisonError::into_inner)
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
        .then(|| serde_json::from_slice(&body).ok())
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
    let mut segments = route.trim_start_matches('/').split('/');
    let (Some("channels"), Some(channel), Some(action), None) = (
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
    ) else {
        return None;
    };
    match (method.as_str(), action) {
        ("POST", "typing") => Some((204, Value::Null)),
        ("GET", "messages") => Some((200, json!([]))),
        ("POST", "messages") => {
            let author = shared
                .dispatches
                .iter()
                .find(|dispatch| dispatch.get("t").and_then(Value::as_str) == Some("READY"))
                .and_then(|ready| ready.pointer("/d/user"))
                .cloned()
                .unwrap_or_else(|| json!({"id": "0", "username": "you"}));
            let field = |name: &str| {
                body.and_then(|body| body.get(name))
                    .cloned()
                    .unwrap_or(Value::Null)
            };
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| {
                    u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
                });
            let id = (now.saturating_sub(1_420_070_400_000) << 22)
                | (shared
                    .next_id
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                    & 0x3f_ffff);
            let message = json!({
                "id": id.to_string(),
                "channel_id": channel,
                "author": author,
                "content": field("content"),
                "nonce": field("nonce"),
                "timestamp": "2026-12-01T00:00:00.000000+00:00",
                "type": 0,
            });
            let _ = shared
                .live
                .send(json!({"op": 0, "t": "MESSAGE_CREATE", "d": message}));
            Some((200, message))
        }
        _ => None,
    }
}
