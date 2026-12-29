use std::time::Duration;

use discidium_model::Status;
use discidium_model::gateway::{Command, Event, Identify, PresenceUpdate};
use discidium_net::Transport;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::{self, UnboundedReceiver};
use tokio::sync::watch;
use tokio::time::timeout;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

use crate::{AppSession, Attention, AttentionFeed, Config, Gateway, GatewayEvent};

const WAIT: Duration = Duration::from_secs(5);

struct Server {
    listener: TcpListener,
    url: String,
}

impl Server {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        Self { listener, url }
    }

    async fn accept(&self) -> Peer {
        let (stream, _) = timeout(WAIT, self.listener.accept())
            .await
            .unwrap()
            .unwrap();
        Peer {
            socket: tokio_tungstenite::accept_async(stream).await.unwrap(),
        }
    }
}

struct Peer {
    socket: WebSocketStream<TcpStream>,
}

impl Peer {
    async fn send(&mut self, value: Value) {
        self.socket
            .send(WsMessage::Text(value.to_string().into()))
            .await
            .unwrap();
    }

    async fn hello(&mut self, interval_ms: u64) {
        self.send(json!({"op": 10, "d": {"heartbeat_interval": interval_ms}}))
            .await;
    }

    async fn recv(&mut self) -> Value {
        loop {
            let message = timeout(WAIT, self.socket.next())
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            if let WsMessage::Text(text) = message {
                return serde_json::from_str(&text).unwrap();
            }
        }
    }

    async fn recv_op(&mut self, op: u64) -> Value {
        loop {
            let value = self.recv().await;
            if value["op"] == op {
                return value;
            }
        }
    }

    async fn dispatch(&mut self, seq: u64, name: &str, data: Value) {
        self.send(json!({"op": 0, "s": seq, "t": name, "d": data}))
            .await;
    }

    async fn ready(&mut self, seq: u64, resume_url: &str) {
        self.dispatch(
            seq,
            "READY",
            json!({
                "user": {"id": "1", "username": "me"},
                "session_id": "session-1",
                "resume_gateway_url": resume_url,
                "guilds": [],
            }),
        )
        .await;
    }

    async fn close(&mut self, code: u16) {
        self.socket
            .close(Some(CloseFrame {
                code: CloseCode::from(code),
                reason: "".into(),
            }))
            .await
            .unwrap();
    }
}

fn config(url: &str) -> Config {
    let mut config = Config::new(
        url,
        9,
        Identify {
            token: "token".to_owned(),
            properties: json!({"os": "test"}),
            capabilities: None,
            intents: None,
            presence: None,
            compress: false,
            large_threshold: None,
            client_state: None,
            qos_token: None,
        },
        Transport::bot().unwrap(),
    );
    config.compress = false;
    config.max_backoff = Duration::from_millis(50);
    config
}

async fn next_event(events: &mut UnboundedReceiver<GatewayEvent>) -> GatewayEvent {
    timeout(WAIT, events.recv()).await.unwrap().unwrap()
}

async fn next_dispatch(events: &mut UnboundedReceiver<GatewayEvent>) -> (u64, Event) {
    loop {
        if let GatewayEvent::Dispatch { seq, event } = next_event(events).await {
            return (seq, event);
        }
    }
}

#[tokio::test]
async fn identifies_and_delivers_events_in_order() {
    let server = Server::start().await;
    let (_gateway, mut events) = Gateway::spawn(config(&server.url));
    let mut peer = server.accept().await;
    peer.hello(45_000).await;
    let identify = peer.recv_op(2).await;
    assert_eq!(identify["d"]["token"], "token");

    peer.ready(1, &server.url).await;
    peer.dispatch(
        2,
        "TYPING_START",
        json!({"channel_id": "5", "user_id": "6", "timestamp": 1}),
    )
    .await;

    let (seq, event) = next_dispatch(&mut events).await;
    assert_eq!((seq, event.name()), (1, "READY"));
    let (seq, event) = next_dispatch(&mut events).await;
    assert_eq!((seq, event.name()), (2, "TYPING_START"));
}

#[tokio::test]
async fn heartbeats_with_the_latest_sequence() {
    let server = Server::start().await;
    let (_gateway, _events) = Gateway::spawn(config(&server.url));
    let mut peer = server.accept().await;
    peer.hello(20).await;
    peer.recv_op(2).await;
    peer.ready(7, &server.url).await;
    loop {
        let heartbeat = peer.recv_op(1).await;
        peer.send(json!({"op": 11})).await;
        if heartbeat["d"] == 7 {
            break;
        }
    }
}

#[tokio::test]
async fn answers_a_heartbeat_request_at_once() {
    let server = Server::start().await;
    let (_gateway, _events) = Gateway::spawn(config(&server.url));
    let mut peer = server.accept().await;
    peer.hello(45_000).await;
    peer.recv_op(2).await;
    peer.send(json!({"op": 1, "d": null})).await;
    peer.recv_op(1).await;
}

#[tokio::test]
async fn resumes_after_a_reconnect_request() {
    let server = Server::start().await;
    let (_gateway, mut events) = Gateway::spawn(config(&server.url));
    let mut first = server.accept().await;
    first.hello(45_000).await;
    first.recv_op(2).await;
    first.ready(1, &server.url).await;
    first
        .dispatch(
            4,
            "TYPING_START",
            json!({"channel_id": "5", "user_id": "6", "timestamp": 1}),
        )
        .await;
    first.send(json!({"op": 7, "d": null})).await;

    let mut second = server.accept().await;
    second.hello(45_000).await;
    let resume = second.recv_op(6).await;
    assert_eq!(resume["d"]["session_id"], "session-1");
    assert_eq!(resume["d"]["seq"], 4);
    assert_eq!(resume["d"]["token"], "token");

    assert_eq!(next_dispatch(&mut events).await.0, 1);
    assert_eq!(next_dispatch(&mut events).await.0, 4);
    assert!(matches!(
        next_event(&mut events).await,
        GatewayEvent::Disconnected {
            resumable: true,
            ..
        }
    ));

    let update = |content| json!({"channel_id":"5", "id":"9", "content":content});
    second
        .dispatch(
            4,
            "TYPING_START",
            json!({"channel_id":"5","user_id":"6","timestamp":1}),
        )
        .await;
    second.dispatch(5, "MESSAGE_UPDATE", update("latest")).await;
    second.dispatch(3, "MESSAGE_UPDATE", update("old")).await;
    second.dispatch(6, "RESUMED", Value::Null).await;
    let (seq, event) = next_dispatch(&mut events).await;
    assert_eq!(seq, 5);
    assert!(
        matches!(event, Event::MessageUpdate(update) if update.content.as_deref() == Some("latest"))
    );
    assert!(matches!(
        next_dispatch(&mut events).await,
        (6, Event::Resumed)
    ));
}

#[tokio::test]
async fn reconnects_when_heartbeats_go_unanswered() {
    let server = Server::start().await;
    let (_gateway, _events) = Gateway::spawn(config(&server.url));
    let mut first = server.accept().await;
    first.hello(20).await;
    first.recv_op(2).await;
    first.ready(1, &server.url).await;
    let mut second = server.accept().await;
    second.hello(45_000).await;
    second.recv_op(6).await;
}

#[tokio::test]
async fn identifies_again_when_the_session_is_gone() {
    let server = Server::start().await;
    let (_gateway, _events) = Gateway::spawn(config(&server.url));
    let mut first = server.accept().await;
    first.hello(45_000).await;
    first.recv_op(2).await;
    first.ready(1, &server.url).await;
    first.close(4009).await;
    let mut second = server.accept().await;
    second.hello(45_000).await;
    second.recv_op(2).await;
}

#[tokio::test]
async fn stops_on_an_authentication_failure() {
    let server = Server::start().await;
    let (_gateway, mut events) = Gateway::spawn(config(&server.url));
    let mut peer = server.accept().await;
    peer.hello(45_000).await;
    peer.recv_op(2).await;
    peer.close(4004).await;
    loop {
        match next_event(&mut events).await {
            GatewayEvent::Fatal { code, .. } => {
                assert_eq!(code, 4004);
                break;
            }
            GatewayEvent::Dispatch { .. } | GatewayEvent::Disconnected { .. } => {}
        }
    }
}

#[tokio::test]
async fn sends_commands() {
    let server = Server::start().await;
    let (gateway, _events) = Gateway::spawn(config(&server.url));
    let mut peer = server.accept().await;
    peer.hello(45_000).await;
    peer.recv_op(2).await;
    gateway
        .send(Command::PresenceUpdate(PresenceUpdate {
            since: None,
            activities: Vec::new(),
            status: Status::Idle,
            afk: false,
        }))
        .unwrap();
    let presence = peer.recv_op(3).await;
    assert_eq!(presence["d"]["status"], "idle");
    assert_eq!(presence["d"]["afk"], false);
}

#[tokio::test]
async fn says_goodbye_and_waits_for_the_server_to_hang_up() {
    let server = Server::start().await;
    let (goodbye, mut goodbyes) = mpsc::channel(1);
    let config = Config {
        goodbye: Some(goodbye),
        ..config(&server.url)
    };
    let (gateway, _events) = Gateway::spawn(config);
    let mut peer = server.accept().await;
    peer.hello(45_000).await;
    peer.recv_op(2).await;
    drop(gateway);
    loop {
        match timeout(WAIT, peer.socket.next()).await.unwrap() {
            None | Some(Err(_)) => panic!("hung up without a goodbye"),
            Some(Ok(WsMessage::Close(frame))) => {
                assert_eq!(frame.map(|frame| frame.code), Some(CloseCode::Normal));
                break;
            }
            Some(Ok(_)) => {}
        }
    }
    let gone = timeout(Duration::from_millis(100), goodbyes.recv()).await;
    assert!(
        gone.is_err(),
        "hung up before the server had read the goodbye"
    );
    drop(peer);
    let finished = timeout(WAIT, goodbyes.recv()).await.unwrap();
    assert!(finished.is_none());
}

fn focused(id: &str) -> Attention {
    Attention {
        active: true,
        session: Some(AppSession {
            id: id.to_owned(),
            started_ms: 5,
        }),
    }
}

fn user_config(url: &str) -> (Config, watch::Sender<Attention>) {
    let sender = watch::Sender::new(Attention::default());
    let mut config = config(url);
    config.attention = Some(AttentionFeed {
        updates: sender.subscribe(),
        in_call: watch::Sender::new(false).subscribe(),
        launch_id: "launch".to_owned(),
    });
    (config, sender)
}

#[tokio::test]
async fn users_report_focus_and_time_spent() {
    let server = Server::start().await;
    let (config, attention) = user_config(&server.url);
    let (_gateway, _events) = Gateway::spawn(config);
    let mut peer = server.accept().await;
    peer.hello(45_000).await;
    let identify = peer.recv_op(2).await;
    assert_eq!(identify["d"]["properties"]["client_app_state"], "unfocused");
    assert_eq!(identify["d"]["qos_token"], "CgA=");
    peer.ready(3, &server.url).await;
    peer.send(json!({"op": 1, "d": null})).await;
    let quiet = peer.recv().await;
    assert_eq!(
        quiet,
        json!({"op": 40, "d": {"seq": 3, "qos": {"active": false, "ver": 32, "reasons": []}}})
    );

    attention.send_replace(focused("first"));
    let spent = peer.recv().await;
    assert_eq!(
        spent,
        json!({"op": 41, "d": {
            "initialization_timestamp": 5, "session_id": "first", "client_launch_id": "launch",
        }})
    );
    let beat = peer.recv().await;
    assert_eq!(
        beat["d"]["qos"],
        json!({"active": true, "ver": 32, "reasons": ["foregrounded"]})
    );
}

#[tokio::test]
async fn a_new_connection_reuses_the_qos_token_from_ready() {
    let server = Server::start().await;
    let (config, attention) = user_config(&server.url);
    attention.send_replace(focused("first"));
    let (_gateway, _events) = Gateway::spawn(config);
    let mut peer = server.accept().await;
    peer.hello(45_000).await;
    let identify = peer.recv_op(2).await;
    assert_eq!(identify["d"]["qos_token"], "CgIIAQ==");
    assert_eq!(
        identify["d"]["properties"]["client_heartbeat_session_id"],
        "first"
    );
    peer.dispatch(
        1,
        "READY",
        json!({
            "user": {"id": "1", "username": "me"}, "session_id": "s", "guilds": [],
            "qos_token": "AQI=",
        }),
    )
    .await;
    peer.recv_op(41).await;
    peer.send(json!({"op": 9, "d": false})).await;
    let mut peer = server.accept().await;
    peer.hello(45_000).await;
    let identify = peer.recv_op(2).await;
    assert_eq!(identify["d"]["qos_token"], "CgIIARICAQI=");
}

#[tokio::test]
async fn a_session_that_starts_while_resuming_is_still_reported() {
    let server = Server::start().await;
    let (config, attention) = user_config(&server.url);
    attention.send_replace(focused("first"));
    let (_gateway, _events) = Gateway::spawn(config);
    let mut peer = server.accept().await;
    peer.hello(45_000).await;
    peer.recv_op(2).await;
    peer.ready(1, &server.url).await;
    assert_eq!(peer.recv_op(41).await["d"]["session_id"], "first");
    peer.recv_op(40).await;

    peer.send(json!({"op": 7, "d": null})).await;
    let mut peer = server.accept().await;
    peer.hello(45_000).await;
    peer.recv_op(6).await;
    attention.send_replace(focused("second"));
    tokio::time::sleep(Duration::from_millis(50)).await;
    peer.dispatch(2, "RESUMED", json!(null)).await;
    assert_eq!(peer.recv_op(41).await["d"]["session_id"], "second");
}

#[tokio::test]
async fn resuming_does_not_repeat_a_reported_session() {
    let server = Server::start().await;
    let (config, attention) = user_config(&server.url);
    attention.send_replace(focused("first"));
    let (_gateway, _events) = Gateway::spawn(config);
    let mut peer = server.accept().await;
    peer.hello(45_000).await;
    peer.recv_op(2).await;
    peer.ready(1, &server.url).await;
    peer.recv_op(41).await;
    peer.send(json!({"op": 7, "d": null})).await;
    let mut peer = server.accept().await;
    peer.hello(45_000).await;
    peer.recv_op(6).await;
    peer.dispatch(2, "RESUMED", json!(null)).await;
    peer.send(json!({"op": 1, "d": null})).await;
    assert_eq!(peer.recv().await["op"], 40);
}
