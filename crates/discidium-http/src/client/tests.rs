use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use discidium_model::ChannelId;
use tokio::net::TcpListener;

use super::*;
use crate::CreateMessage;

async fn serve(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    url
}

fn client(base_url: String, auth: Auth) -> Client {
    Client::new(Config {
        base_url,
        auth,
        transport: Transport::bot().unwrap(),
        headers: Arc::new(|| {
            Ok(vec![(
                "x-super-properties",
                "eyJvcyI6InRlc3QifQ==".to_owned(),
            )])
        }),
        tap: None,
        max_retries: 2,
    })
}

#[tokio::test]
async fn sends_user_headers() {
    let seen = Arc::new(Mutex::new(HeaderMap::new()));
    let captured = Arc::clone(&seen);
    let url = serve(Router::new().route(
        "/users/@me",
        get(move |headers: HeaderMap| async move {
            *captured.lock().unwrap() = headers;
            r#"{"id":"1","username":"me"}"#
        }),
    ))
    .await;
    let response = client(url, Auth::User("user-token".to_owned()))
        .execute(&Endpoint::CurrentUser)
        .await
        .unwrap();
    let user: discidium_model::User = response.json().unwrap();
    assert_eq!(user.username, "me");
    let headers = seen.lock().unwrap().clone();
    assert_eq!(headers["authorization"], "user-token");
    assert_eq!(headers["x-super-properties"], "eyJvcyI6InRlc3QifQ==");
}

#[tokio::test]
async fn bots_get_a_prefix() {
    let seen = Arc::new(Mutex::new(HeaderMap::new()));
    let captured = Arc::clone(&seen);
    let url = serve(Router::new().route(
        "/users/@me",
        get(move |headers: HeaderMap| async move {
            *captured.lock().unwrap() = headers;
            r#"{"id":"1","username":"bot"}"#
        }),
    ))
    .await;
    client(url, Auth::Bot("bot-token".to_owned()))
        .execute(&Endpoint::CurrentUser)
        .await
        .unwrap();
    let headers = seen.lock().unwrap().clone();
    assert_eq!(headers["authorization"], "Bot bot-token");
}

#[tokio::test]
async fn retries_after_a_429() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let url = serve(Router::new().route(
        "/channels/5/messages",
        post(move |body: String| async move {
            let call = counter.fetch_add(1, Ordering::SeqCst);
            if call == 0 {
                return (
                    StatusCode::TOO_MANY_REQUESTS,
                    r#"{"message":"slow down","retry_after":0.05,"global":false}"#.to_owned(),
                )
                    .into_response();
            }
            let sent: CreateMessage = serde_json::from_str(&body).unwrap();
            format!(
                r#"{{"id":"9","channel_id":"5","author":{{"id":"1","username":"me"}},"content":"{}","timestamp":"t","nonce":"{}"}}"#,
                sent.content,
                sent.nonce.unwrap_or_default()
            )
            .into_response()
        }),
    ))
    .await;
    let response = client(url, Auth::User("t".to_owned()))
        .execute(&Endpoint::CreateMessage {
            channel: ChannelId::new(5),
            message: CreateMessage {
                mobile_network_type: None,
                content: "hello".to_owned(),
                nonce: Some("42".to_owned()),
                tts: false,
                message_reference: None,
                allowed_mentions: None,
                flags: 0,
                attachments: Vec::new(),
                sticker_ids: Vec::new(),
                poll: None,
            },
        })
        .await
        .unwrap();
    let message: discidium_model::Message = response.json().unwrap();
    assert_eq!(message.content, "hello");
    assert_eq!(message.nonce_str().as_deref(), Some("42"));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn gives_up_after_the_retry_limit() {
    let url = serve(Router::new().route(
        "/users/@me",
        get(|| async {
            (
                StatusCode::TOO_MANY_REQUESTS,
                r#"{"message":"no","retry_after":0.01,"global":true}"#,
            )
        }),
    ))
    .await;
    let error = client(url, Auth::User("t".to_owned()))
        .execute(&Endpoint::CurrentUser)
        .await
        .unwrap_err();
    assert!(matches!(error, Error::RateLimited { .. }), "{error}");
}

#[tokio::test]
async fn waits_when_the_bucket_is_empty() {
    let url = serve(Router::new().route(
        "/channels/5/typing",
        post(|| async {
            (
                StatusCode::NO_CONTENT,
                [
                    ("x-ratelimit-remaining", "0"),
                    ("x-ratelimit-reset-after", "0.3"),
                ],
            )
        }),
    ))
    .await;
    let client = client(url, Auth::User("t".to_owned()));
    let typing = Endpoint::TriggerTyping {
        channel: ChannelId::new(5),
    };
    client.execute(&typing).await.unwrap();
    let start = Instant::now();
    client.execute(&typing).await.unwrap();
    assert!(start.elapsed() >= Duration::from_millis(250));
}

#[tokio::test]
async fn stops_when_discord_wants_a_captcha() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let url = serve(Router::new().route(
        "/channels/5/typing",
        post(move || async move {
            counter.fetch_add(1, Ordering::SeqCst);
            (
                StatusCode::BAD_REQUEST,
                r#"{"captcha_key":["captcha-required"],"captcha_sitekey":"s","captcha_service":"hcaptcha"}"#,
            )
        }),
    ))
    .await;
    let error = client(url, Auth::User("t".to_owned()))
        .execute(&Endpoint::TriggerTyping {
            channel: ChannelId::new(5),
        })
        .await
        .unwrap_err();
    assert!(matches!(error, Error::Captcha(_)), "{error}");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn reports_api_errors() {
    let url = serve(Router::new().route(
        "/users/@me",
        get(|| async {
            (
                StatusCode::UNAUTHORIZED,
                r#"{"message":"401: Unauthorized","code":0}"#,
            )
        }),
    ))
    .await;
    let error = client(url, Auth::User("bad".to_owned()))
        .execute(&Endpoint::CurrentUser)
        .await
        .unwrap_err();
    let Error::Api {
        status,
        code,
        message,
    } = error
    else {
        panic!("expected an API error, got {error}");
    };
    assert_eq!((status, code), (401, Some(0)));
    assert_eq!(message, "401: Unauthorized");
}

#[tokio::test]
async fn slow_mode_is_reported_instead_of_waited_out() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let url = serve(Router::new().route(
        "/channels/5/typing",
        post(move || async move {
            counter.fetch_add(1, Ordering::SeqCst);
            (
                StatusCode::TOO_MANY_REQUESTS,
                r#"{"message":"Slowmode","code":20016,"retry_after":7200.0,"global":false}"#,
            )
        }),
    ))
    .await;
    let error = client(url, Auth::User("t".to_owned()))
        .execute(&Endpoint::TriggerTyping {
            channel: ChannelId::new(5),
        })
        .await
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "slow mode is on here. You can try again in 2 hours"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_long_wait_is_never_held_open() {
    let url = serve(Router::new().route(
        "/users/@me",
        get(|| async {
            (
                StatusCode::TOO_MANY_REQUESTS,
                r#"{"message":"no","retry_after":600.0,"global":true}"#,
            )
        }),
    ))
    .await;
    let client = client(url, Auth::User("t".to_owned()));
    for _ in 0..2 {
        let error = client.execute(&Endpoint::CurrentUser).await.unwrap_err();
        assert!(error.to_string().ends_with("10 minutes"), "{error}");
    }
}

#[test]
fn waits_are_spoken_plainly() {
    for (seconds, words) in [
        (0.4, "1 second"),
        (30.0, "30 seconds"),
        (90.0, "2 minutes"),
        (3600.0 * 6.0, "6 hours"),
    ] {
        assert_eq!(spoken(Duration::from_secs_f64(seconds)), words);
    }
}
