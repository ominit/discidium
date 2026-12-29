use std::sync::Arc;

use axum::extract::State;
use axum::extract::ws::{CloseFrame, Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use serde_json::{Value, json};

use super::{FakeDiscord, Shared};

impl FakeDiscord {
    pub fn disconnect(&self, code: u16) {
        let _ = self.shared.disconnect.send(code);
    }
}

pub(super) async fn gateway(
    State(shared): State<Arc<Shared>>,
    upgrade: WebSocketUpgrade,
) -> Response {
    upgrade
        .max_message_size(64 << 20)
        .on_upgrade(move |socket| session(socket, shared))
}

async fn session(mut socket: WebSocket, shared: Arc<Shared>) {
    let mut live = shared.live.subscribe();
    let mut disconnect = shared.disconnect.subscribe();
    let mut seq = 0;
    let mut identified = false;
    let hello = json!({"op": 10, "d": {"heartbeat_interval": shared.heartbeat_interval}});
    if send(&mut socket, &hello).await.is_err() {
        return;
    }
    loop {
        let replies = tokio::select! {
            code = disconnect.recv() => {
                let close = code.ok().map(|code| CloseFrame { code, reason: "".into() });
                let _ = socket.send(WsMessage::Close(close)).await;
                return;
            }
            message = socket.recv() => {
                let Some(Ok(message)) = message else { return };
                let WsMessage::Text(text) = message else { continue };
                let Ok(payload) = serde_json::from_str::<Value>(text.as_str()) else { continue };
                let op = payload.get("op").and_then(Value::as_u64);
                let data = payload.get("d").cloned().unwrap_or_default();
                Shared::lock(&shared.sent).push(payload);
                shared.changed.notify_waiters();
                match op {
                    Some(1 | 40) => vec![json!({"op": 11})],
                    Some(2) => {
                        identified = true;
                        shared.dispatches.iter()
                            .map(|dispatch| greeting(dispatch, data.get("intents").is_some()))
                            .chain(shared.ongoing_calls(None))
                            .collect()
                    }
                    Some(13) => shared.ongoing_calls(data.get("channel_id").and_then(Value::as_str)),
                    Some(4) => shared.change_voice(&data),
                    Some(18) => shared.streams.create(&shared.me(), &data).await,
                    Some(op @ (19 | 20)) => shared.streams.answer(op, &data).await,
                    Some(6) => {
                        identified = true;
                        seq = data.get("seq").and_then(Value::as_u64).unwrap_or_default();
                        vec![json!({"op": 0, "t": "RESUMED", "d": null})]
                    }
                    _ => Vec::new(),
                }
            }
            pushed = live.recv(), if identified => {
                let Ok(pushed) = pushed else { continue };
                vec![pushed]
            }
        };
        for mut reply in replies {
            if reply.get("t").and_then(Value::as_str) == Some("READY") {
                *Shared::lock(&shared.voice_channel) = Value::Null;
            }
            if reply.get("op").and_then(Value::as_u64) == Some(0)
                && let Some(object) = reply.as_object_mut()
            {
                seq += 1;
                object.insert("s".to_owned(), json!(seq));
            }
            if send(&mut socket, &reply).await.is_err() {
                return;
            }
        }
    }
}

fn greeting(dispatch: &Value, bot: bool) -> Value {
    let mut dispatch = dispatch.clone();
    if dispatch.get("t").and_then(Value::as_str) == Some("READY")
        && let Some(data) = dispatch.get_mut("d").and_then(Value::as_object_mut)
    {
        data.remove("resume_gateway_url");
        if bot && let Some(user) = data.get_mut("user").and_then(Value::as_object_mut) {
            user.insert("bot".to_owned(), json!(true));
        }
    }
    dispatch
}

async fn send(socket: &mut WebSocket, value: &Value) -> Result<(), axum::Error> {
    socket.send(WsMessage::Text(value.to_string().into())).await
}
