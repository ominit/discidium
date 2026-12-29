use std::sync::Mutex;

use axum::Router;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use super::*;

type Seen = Arc<Mutex<Vec<(HeaderMap, Value)>>>;

async fn login(router: Router, solved: &Arc<Mutex<Vec<Captcha>>>) -> Login {
    let router = router.route(
        "/experiments",
        get(|| async { r#"{"fingerprint":"1.fingerprint"}"# }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let solved = Arc::clone(solved);
    Login {
        app: WebApp {
            page: String::new(),
            remote_auth: String::new(),
            api: format!("http://{address}"),
        },
        transport: Transport::browser(&Arc::default(), "en-US").unwrap(),
        properties: ClientProperties::detect(),
        liveness: Arc::default(),
        fingerprint: Fingerprint::default(),
        solve_captcha: Arc::new(move |captcha| {
            solved.lock().unwrap().push(captcha);
            Box::pin(async { Ok("solved".to_owned()) })
        }),
    }
}

fn replies(seen: &Seen, replies: Vec<(StatusCode, Value)>) -> axum::routing::MethodRouter {
    let seen = Arc::clone(seen);
    let replies = Arc::new(Mutex::new(replies.into_iter()));
    post(move |headers: HeaderMap, body: String| async move {
        assert!(!headers.contains_key("authorization"));
        seen.lock()
            .unwrap()
            .push((headers, serde_json::from_str(&body).unwrap()));
        let (status, reply) = replies.lock().unwrap().next().unwrap();
        (status, reply.to_string())
    })
}

fn wants_captcha() -> (StatusCode, Value) {
    (
        StatusCode::BAD_REQUEST,
        json!({
            "captcha_key": ["captcha-required"],
            "captcha_service": "hcaptcha",
            "captcha_sitekey": "site",
            "captcha_session_id": "session",
            "captcha_rqdata": "data",
            "captcha_rqtoken": "token",
        }),
    )
}

#[tokio::test]
async fn a_solved_captcha_is_sent_with_the_same_login() {
    let (seen, solved) = (Seen::default(), Arc::default());
    let router = Router::new().route(
        "/auth/login",
        replies(
            &seen,
            vec![
                wants_captcha(),
                (StatusCode::OK, json!({"token": "the-token"})),
            ],
        ),
    );
    let password = crate::identity::random_uuid();
    let reply = login(router, &solved)
        .await
        .password("ada@example.com", &password)
        .await
        .unwrap();
    assert!(matches!(reply, LoginReply::Token(token) if token == "the-token"));
    let solved = solved.lock().unwrap().clone();
    assert_eq!(solved.len(), 1);
    assert_eq!(solved[0].site_key.as_deref(), Some("site"));
    assert_eq!(solved[0].request_data.as_deref(), Some("data"));
    let seen = seen.lock().unwrap();
    assert_eq!(seen[0].1, seen[1].1);
    assert_eq!(seen[0].1["login"], "ada@example.com");
    assert!(seen[0].1["password"] == password);
    assert_eq!(seen[0].0["x-fingerprint"], "1.fingerprint");
    assert!(!seen[0].0.contains_key("x-captcha-key"));
    assert_eq!(seen[1].0["x-captcha-key"], "solved");
    assert_eq!(seen[1].0["x-captcha-rqtoken"], "token");
    assert_eq!(seen[1].0["x-captcha-session-id"], "session");
}

#[tokio::test]
async fn gives_up_when_every_captcha_is_refused() {
    let (seen, solved) = (Seen::default(), Arc::default());
    let router = Router::new().route(
        "/auth/login",
        replies(
            &seen,
            (0..=CAPTCHA_ROUNDS).map(|_| wants_captcha()).collect(),
        ),
    );
    let result = login(router, &solved)
        .await
        .password("ada", &crate::identity::random_uuid())
        .await;
    assert!(matches!(result, Err(LoginError::Http(Error::Captcha(_)))));
    assert_eq!(solved.lock().unwrap().len(), CAPTCHA_ROUNDS);
    assert_eq!(seen.lock().unwrap().len(), CAPTCHA_ROUNDS + 1);
}

#[tokio::test]
async fn a_second_factor_finishes_the_login() {
    let (seen, solved) = (Seen::default(), Arc::default());
    let router = Router::new()
        .route(
            "/auth/login",
            replies(
                &seen,
                vec![(
                    StatusCode::OK,
                    json!({
                        "user_id": "5",
                        "mfa": true,
                        "ticket": "the-ticket",
                        "login_instance_id": "instance",
                        "totp": true,
                        "sms": true,
                        "backup": false,
                        "webauthn": null,
                    }),
                )],
            ),
        )
        .route(
            "/auth/mfa/sms/send",
            replies(
                &seen,
                vec![(StatusCode::OK, json!({"phone": "+*******0085"}))],
            ),
        )
        .route(
            "/auth/mfa/totp",
            replies(&seen, vec![(StatusCode::OK, json!({"token": "the-token"}))]),
        );
    let login = login(router, &solved).await;
    let LoginReply::SecondFactor(factor) = login
        .password("ada", &crate::identity::random_uuid())
        .await
        .unwrap()
    else {
        panic!("expected a second factor");
    };
    assert_eq!(factor.methods, [MfaMethod::Totp, MfaMethod::Sms]);
    assert_eq!(login.text_code(&factor).await.unwrap(), "+*******0085");
    let token = login
        .verify(&factor, MfaMethod::Totp, "123456")
        .await
        .unwrap();
    assert_eq!(token, "the-token");
    let seen = seen.lock().unwrap();
    assert_eq!(seen[1].1, json!({"ticket": "the-ticket"}));
    assert_eq!(
        seen[2].1,
        json!({
            "code": "123456",
            "ticket": "the-ticket",
            "login_source": null,
            "gift_code_sku_id": null,
            "login_instance_id": "instance",
        })
    );
}

#[tokio::test]
async fn refused_logins_say_why() {
    let (seen, solved) = (Seen::default(), Arc::default());
    let invalid = json!({
        "code": 50035,
        "message": "Invalid Form Body",
        "errors": {
            "login": {"_errors": [{"code": "INVALID_LOGIN", "message": "Login or password is invalid."}]},
            "password": {"_errors": [{"code": "INVALID_LOGIN", "message": "Login or password is invalid."}]},
        },
    });
    let router = Router::new().route(
        "/auth/login",
        replies(
            &seen,
            vec![
                (StatusCode::BAD_REQUEST, invalid),
                (
                    StatusCode::FORBIDDEN,
                    json!({"user_id": "5", "suspended_user_token": "secret"}),
                ),
                (
                    StatusCode::TOO_MANY_REQUESTS,
                    json!({"message": "You are being rate limited.", "retry_after": 60.0}),
                ),
            ],
        ),
    );
    let login = login(router, &solved).await;
    let mut said = Vec::new();
    for _ in 0..3 {
        let Err(error) = login.password("ada", &crate::identity::random_uuid()).await else {
            panic!("expected a refusal");
        };
        said.push(error.to_string());
    }
    assert_eq!(
        said[0],
        "Discord returned 400: Login or password is invalid."
    );
    assert!(said[1].contains("suspended"), "{}", said[1]);
    assert!(!said[1].contains("secret"));
    assert!(said[2].contains("60 seconds"), "{}", said[2]);
}
