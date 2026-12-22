use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;

use super::*;

fn recording() -> Recording {
    Recording {
        entries: vec![
            Entry::GatewaySent {
                payload: json!({"op": 2, "d": {"token": "<redacted>"}}),
            },
            Entry::GatewayReceived {
                payload: json!({"op": 10, "d": {"heartbeat_interval": 1}}),
            },
            Entry::GatewayReceived {
                payload: json!({"op": 0, "s": 7, "t": "READY", "d": {"session_id": "s"}}),
            },
            Entry::GatewayReceived {
                payload: json!({"op": 11}),
            },
            Entry::Http {
                method: "GET".to_owned(),
                path: "/users/@me".to_owned(),
                request: None,
                status: 200,
                response: json!({"id": "1", "username": "me"}),
            },
        ],
    }
}

async fn next_json(
    socket: &mut tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
) -> Value {
    loop {
        if let Some(Ok(Message::Text(text))) = socket.next().await {
            return serde_json::from_str(&text).unwrap();
        }
    }
}

#[test]
fn strips_api_versions() {
    assert_eq!(strip_version("/api/v9/users/@me"), "/users/@me");
    assert_eq!(
        strip_version("/api/v10/channels/1/messages?limit=50"),
        "/channels/1/messages?limit=50"
    );
}

#[tokio::test]
async fn replays_dispatches_after_identify() {
    let fake = FakeDiscord::start(&recording()).await.unwrap();
    let (mut socket, _) = tokio_tungstenite::connect_async(fake.gateway_url())
        .await
        .unwrap();
    assert_eq!(next_json(&mut socket).await["op"], 10);
    socket
        .send(Message::Text(r#"{"op":2,"d":{"token":"x"}}"#.into()))
        .await
        .unwrap();
    let ready = next_json(&mut socket).await;
    assert_eq!(
        (ready["t"].as_str(), ready["s"].as_u64()),
        (Some("READY"), Some(1))
    );

    socket
        .send(Message::Text(r#"{"op":1,"d":1}"#.into()))
        .await
        .unwrap();
    assert_eq!(next_json(&mut socket).await["op"], 11);

    fake.dispatch("TYPING_START", json!({"channel_id": "1"}));
    let pushed = next_json(&mut socket).await;
    assert_eq!(
        (pushed["t"].as_str(), pushed["s"].as_u64()),
        (Some("TYPING_START"), Some(2))
    );
    assert_eq!(fake.sent().len(), 2);
}

#[tokio::test]
async fn serves_recorded_and_scripted_responses() {
    let fake = FakeDiscord::start(&recording()).await.unwrap();
    fake.respond("POST", "/channels/5/typing", 204, Value::Null);
    let client = reqwest_like_get(&format!("{}/v9/users/@me", fake.api_url())).await;
    assert!(client.contains("\"username\":\"me\""));
    let missing = reqwest_like_get(&format!("{}/v9/nope", fake.api_url())).await;
    assert!(missing.contains("no recorded response"));
    assert!(
        fake.wait_until(Duration::from_secs(1), |fake| fake.requests().len() == 2)
            .await
    );
    assert_eq!(
        fake.requests().first().map(|request| request.path.as_str()),
        Some("/users/@me")
    );
}

async fn reqwest_like_get(url: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let url = url.strip_prefix("http://").unwrap();
    let (host, path) = url.split_once('/').unwrap();
    let mut stream = tokio::net::TcpStream::connect(host).await.unwrap();
    stream
        .write_all(
            format!("GET /{path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").as_bytes(),
        )
        .await
        .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    response
}
