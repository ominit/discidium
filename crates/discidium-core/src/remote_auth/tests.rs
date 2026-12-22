use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::ws::{Message as Ws, WebSocket as Server, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use rsa::PublicKey;
use rsa::pkcs8::DecodePublicKey;
use tokio::net::TcpListener;

use discidium_http::WebApp;
use discidium_net::Transport;

use super::*;
use crate::{ClientProperties, Fingerprint};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phone {
    Accepts,
    Cancels,
    Ignores,
    Impostor,
    NeedsCaptcha,
}

async fn say(socket: &mut Server, value: Value) {
    socket
        .send(Ws::Text(value.to_string().into()))
        .await
        .unwrap();
}

async fn hear(socket: &mut Server) -> Value {
    let Ws::Text(text) = socket.recv().await.unwrap().unwrap() else {
        panic!("expected text");
    };
    serde_json::from_str(&text).unwrap()
}

fn encrypt(key: &PublicKey, bytes: &[u8]) -> String {
    let sealed = key
        .encrypt(&mut UnwrapErr(SysRng), Oaep::<Sha256>::new(), bytes)
        .unwrap();
    STANDARD.encode(sealed)
}

async fn phone(mut socket: Server, behaviour: Phone, public: Arc<Mutex<Option<PublicKey>>>) {
    say(
        &mut socket,
        json!({"op": "hello", "timeout_ms": 100_000, "heartbeat_interval": 40_000}),
    )
    .await;
    let init = hear(&mut socket).await;
    assert_eq!(init["op"], "init");
    let der = STANDARD
        .decode(init["encoded_public_key"].as_str().unwrap())
        .unwrap();
    let key = PublicKey::from_public_key_der(&der).unwrap();
    *public.lock().unwrap() = Some(key.clone());
    say(
        &mut socket,
        json!({"op": "nonce_proof", "encrypted_nonce": encrypt(&key, b"\xff\xfe nonce")}),
    )
    .await;
    let proof = hear(&mut socket).await;
    assert_eq!(proof["nonce"], URL_SAFE_NO_PAD.encode(b"\xff\xfe nonce"));
    let fingerprint = if behaviour == Phone::Impostor {
        "someone-else".to_owned()
    } else {
        URL_SAFE_NO_PAD.encode(Sha256::digest(&der))
    };
    say(
        &mut socket,
        json!({"op": "pending_remote_init", "fingerprint": fingerprint}),
    )
    .await;
    match behaviour {
        Phone::Impostor => {}
        Phone::Ignores => {
            socket
                .send(Ws::Close(Some(axum::extract::ws::CloseFrame {
                    code: 4003,
                    reason: "".into(),
                })))
                .await
                .unwrap();
        }
        Phone::Accepts | Phone::Cancels | Phone::NeedsCaptcha => {
            say(
                &mut socket,
                json!({"op": "pending_ticket", "encrypted_user_payload": encrypt(&key, b"5:0:0:ada")}),
            )
            .await;
            let last = if behaviour == Phone::Cancels {
                json!({"op": "cancel"})
            } else {
                json!({"op": "pending_login", "ticket": "the-ticket"})
            };
            say(&mut socket, last).await;
        }
    }
    while socket.recv().await.is_some_and(|message| message.is_ok()) {}
}

async fn attempt(behaviour: Phone) -> (Result<String, LoginError>, Vec<RemoteAuthStep>) {
    let public = Arc::new(Mutex::new(None));
    let for_login = Arc::clone(&public);
    let router = Router::new()
        .route(
            "/remote",
            get(move |upgrade: WebSocketUpgrade| async move {
                upgrade.on_upgrade(move |socket| phone(socket, behaviour, public))
            }),
        )
        .route(
            "/experiments",
            get(|| async { r#"{"fingerprint":"1.fingerprint","installation":"1.b"}"# }),
        )
        .route(
            "/users/@me/remote-auth/login",
            post(move |headers: HeaderMap, body: String| async move {
                assert_eq!(headers["x-fingerprint"], "1.fingerprint");
                assert!(!headers.contains_key("authorization"));
                assert_eq!(body, r#"{"ticket":"the-ticket"}"#);
                if behaviour == Phone::NeedsCaptcha {
                    let body = json!({"captcha_key": ["captcha-required"]});
                    return (StatusCode::BAD_REQUEST, body.to_string());
                }
                let key = for_login.lock().unwrap().clone().unwrap();
                let body = json!({"encrypted_token": encrypt(&key, b"the-token")});
                (StatusCode::OK, body.to_string())
            }),
        );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let login = Login {
        app: WebApp {
            page: String::new(),
            remote_auth: format!("ws://{address}/remote"),
            api: format!("http://{address}"),
        },
        transport: Transport::browser(&Arc::default(), "en-US").unwrap(),
        properties: ClientProperties::detect(),
        liveness: Arc::default(),
        fingerprint: Fingerprint::default(),
        solve_captcha: Arc::new(|_| Box::pin(async { Err(LoginError::CaptchaTimedOut) })),
    };
    let steps = Mutex::new(Vec::new());
    let result = login.scan(|step| steps.lock().unwrap().push(step)).await;
    (result, steps.into_inner().unwrap())
}

#[tokio::test]
async fn a_scanned_code_becomes_a_token() {
    let (token, steps) = attempt(Phone::Accepts).await;
    assert_eq!(token.unwrap(), "the-token");
    let [
        RemoteAuthStep::Code(code),
        RemoteAuthStep::Scanned { username },
    ] = steps.as_slice()
    else {
        panic!("unexpected steps {steps:?}");
    };
    assert!(code.starts_with("https://discord.com/ra/"), "{code}");
    assert_eq!(username, "ada");
}

#[tokio::test]
async fn cancelling_expiring_and_captchas_are_told_apart() {
    let (cancelled, expired, captcha) = tokio::join!(
        attempt(Phone::Cancels),
        attempt(Phone::Ignores),
        attempt(Phone::NeedsCaptcha)
    );
    assert!(matches!(cancelled.0, Err(LoginError::Cancelled)));
    assert!(matches!(expired.0, Err(LoginError::Expired)));
    assert!(matches!(captcha.0, Err(LoginError::CaptchaTimedOut)));
}

#[tokio::test]
async fn a_code_for_another_key_is_never_shown() {
    let (result, steps) = attempt(Phone::Impostor).await;
    assert!(matches!(result, Err(LoginError::Protocol(_))));
    assert!(steps.is_empty());
}
