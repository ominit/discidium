use discidium_http::MemberChange;
use discidium_replay::{FakeDiscord, Recording};
use serde_json::json;

use super::*;
use crate::session::tests::{WAIT, connected, wait_for};

const GUILD: GuildId = GuildId::new(2000);
const ADA: UserId = UserId::new(1001);

async fn finished(events: &mut UnboundedReceiver<ClientEvent>, wanted: ActionId) -> Option<String> {
    let done = wait_for(
        events,
        |event| matches!(event, ClientEvent::Server(ServerEvent::Finished { id, .. }) if *id == wanted),
    )
    .await;
    if let ClientEvent::Server(ServerEvent::Finished { result, .. }) = done {
        result.err()
    } else {
        None
    }
}

#[tokio::test]
async fn offline_actions_do_not_replace_lists_or_run_after_reconnect() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    session.load_invites(GUILD);
    session.load_bans(GUILD, None);
    for _ in 0..2 {
        wait_for(&mut events, |event| {
            matches!(
                event,
                ClientEvent::Server(ServerEvent::Finished { result: Ok(()), .. })
            )
        })
        .await;
    }
    let before = fake.requests().len();
    session
        .shared
        .publish(&ClientEvent::Connection(ConnectionState::Reconnecting {
            reason: "disconnected".to_owned(),
        }));
    session.load_invites(GUILD);
    session.load_bans(GUILD, None);
    let id = session.manage(
        ServerRequest::Kick {
            guild: GUILD,
            user: ADA,
        },
        None,
    );
    session
        .shared
        .publish(&ClientEvent::Connection(ConnectionState::Connected));
    assert_eq!(
        finished(&mut events, id).await,
        Some(Error::Offline.to_string())
    );
    assert!(matches!(
        session.cache().invites(GUILD),
        Some(Listing::Ready(_))
    ));
    assert!(matches!(
        session.cache().bans(GUILD),
        Some(Listing::Ready(_))
    ));
    assert_eq!(fake.requests().len(), before);
}

#[tokio::test]
async fn a_disconnect_while_waiting_for_verification_stops_the_retry() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let path = "/guilds/2000/members/1001";
    fake.respond(
        "DELETE",
        path,
        401,
        json!({ "code": 60003, "mfa": { "ticket": "t", "methods": [{ "type": "totp" }] } }),
    );
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    let id = session.manage(
        ServerRequest::Kick {
            guild: GUILD,
            user: ADA,
        },
        None,
    );
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::Server(ServerEvent::CheckNeeded(_)))
    })
    .await;
    session
        .shared
        .publish(&ClientEvent::Connection(ConnectionState::Reconnecting {
            reason: "disconnected".to_owned(),
        }));
    let waiting = session.shared.waiting_check().take().unwrap();
    waiting.answer.send("proof".to_owned()).unwrap();
    assert_eq!(
        finished(&mut events, id).await,
        Some(Error::Offline.to_string())
    );
    assert_eq!(
        fake.requests()
            .iter()
            .filter(|request| request.path == path)
            .count(),
        1
    );
}

#[tokio::test]
async fn a_ban_carries_its_reason_and_shows_in_the_list() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    session.load_bans(GUILD, None);
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::Server(ServerEvent::Finished { .. }))
    })
    .await;
    let id = session.manage(
        ServerRequest::Ban {
            guild: GUILD,
            user: ADA,
            delete_seconds: 3600,
        },
        Some("  sp\u{e4}m: a lot ".to_owned()),
    );
    assert_eq!(finished(&mut events, id).await, None);
    let sent = fake.requests().pop().unwrap();
    assert_eq!(sent.method, "PUT");
    assert_eq!(sent.path, "/guilds/2000/bans/1001");
    assert_eq!(sent.body, Some(json!({ "delete_message_seconds": 3600 })));
    assert_eq!(sent.headers["x-audit-log-reason"], "sp%C3%A4m%3A%20a%20lot");
    let cache = session.cache();
    let Some(Listing::Ready(bans)) = cache.bans(GUILD) else {
        panic!("bans are not loaded");
    };
    assert_eq!(
        bans.people[&ADA].reason.as_deref(),
        Some("sp\u{e4}m: a lot")
    );
    assert!(!cache.is_member(GUILD, ADA));
    drop(cache);
}

#[tokio::test]
async fn refused_changes_say_why_and_change_nothing() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    fake.respond(
        "PATCH",
        "/guilds/2000/members/1001",
        403,
        json!({ "message": "Missing Permissions", "code": 50013 }),
    );
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    let id = session.manage(
        ServerRequest::ChangeMember {
            guild: GUILD,
            user: ADA,
            change: MemberChange::Nickname(Some("Countess".to_owned())),
        },
        None,
    );
    let error = finished(&mut events, id).await.unwrap();
    assert!(error.contains("Missing Permissions"), "{error}");
    assert_eq!(session.cache().nickname(GUILD, ADA), None);
}

#[tokio::test]
async fn a_two_factor_code_lets_the_same_request_through() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let kick = "/guilds/2000/members/1001";
    let needed = json!({
        "message": "Two factor is required for this operation",
        "code": 60003,
        "mfa": { "ticket": "t1", "methods": [
            { "type": "webauthn", "challenge": "{}" },
            { "type": "totp", "backup_codes_allowed": true },
        ] },
    });
    fake.respond("DELETE", kick, 401, needed);
    fake.respond("DELETE", kick, 204, serde_json::Value::Null);
    fake.respond(
        "POST",
        "/mfa/finish",
        400,
        json!({ "message": "Invalid code", "code": 60008 }),
    );
    fake.respond("POST", "/mfa/finish", 200, json!({ "token": "proof" }));
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    let id = session.manage(
        ServerRequest::Kick {
            guild: GUILD,
            user: ADA,
        },
        None,
    );
    let asked = wait_for(&mut events, |event| {
        matches!(event, ClientEvent::Server(ServerEvent::CheckNeeded(_)))
    })
    .await;
    let ClientEvent::Server(ServerEvent::CheckNeeded(asked)) = asked else {
        panic!("not a check");
    };
    assert_eq!(
        asked.check.methods,
        [CheckMethod::Totp, CheckMethod::Backup]
    );
    session.answer_check(CheckMethod::Totp, "000000".to_owned());
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::Server(ServerEvent::CheckFailed { .. }))
    })
    .await;
    session.answer_check(CheckMethod::Totp, "123456".to_owned());
    assert_eq!(finished(&mut events, id).await, None);
    let requests = fake.requests();
    let codes: Vec<_> = requests
        .iter()
        .filter(|request| request.path == "/mfa/finish")
        .filter_map(|request| request.body.clone())
        .collect();
    assert_eq!(
        codes[1],
        json!({ "ticket": "t1", "mfa_type": "totp", "data": "123456" })
    );
    let kicks: Vec<_> = requests
        .iter()
        .filter(|request| request.path == kick)
        .map(|request| request.headers.get(CHECK_HEADER).cloned())
        .collect();
    assert_eq!(kicks, [None, Some("proof".parse().unwrap())]);
}

#[tokio::test]
async fn giving_up_on_the_code_ends_the_request() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    fake.respond(
        "DELETE",
        "/guilds/2000/members/1001",
        401,
        json!({ "code": 60003, "mfa": { "ticket": "t", "methods": [{ "type": "totp" }] } }),
    );
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    let id = session.manage(
        ServerRequest::Kick {
            guild: GUILD,
            user: ADA,
        },
        None,
    );
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::Server(ServerEvent::CheckNeeded(_)))
    })
    .await;
    session.cancel_check(id);
    assert_eq!(
        finished(&mut events, id).await.as_deref(),
        Some("cancelled")
    );
}

#[tokio::test]
async fn a_solved_captcha_is_sent_with_the_retry() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let path = "/channels/2101/invites";
    fake.respond(
        "POST",
        path,
        400,
        json!({
            "captcha_key": ["captcha-required"], "captcha_service": "hcaptcha",
            "captcha_sitekey": "site", "captcha_rqtoken": "round",
        }),
    );
    fake.respond("POST", path, 200, json!({ "code": "abc" }));
    let mut config = crate::session::tests::config(&fake, AccountKind::User);
    config.solve_captcha = Some(Arc::new(|captcha| {
        Box::pin(async move { Ok(format!("answer for {}", captcha.site_key.unwrap())) })
    }));
    let session = Session::start(config).unwrap();
    let mut events = session.subscribe();
    let id = session.manage(
        ServerRequest::CreateInvite {
            channel: ChannelId::new(2101),
            invite: discidium_http::NewInvite {
                max_age: 0,
                max_uses: 1,
                temporary: false,
            },
            location: "Guild Header",
        },
        None,
    );
    assert_eq!(finished(&mut events, id).await, None);
    let retry = fake
        .requests()
        .into_iter()
        .rfind(|request| request.path == path)
        .unwrap();
    assert_eq!(retry.headers["x-captcha-key"], "answer for site");
    assert_eq!(retry.headers["x-captcha-rqtoken"], "round");
}

#[tokio::test]
async fn an_invite_reaches_a_friend_with_no_open_conversation() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    let id = session.send_to_person(UserId::new(1002), "https://discord.gg/abc".to_owned());
    assert_eq!(finished(&mut events, id).await, None);
    let arrived = fake
        .wait_until(WAIT, |fake| {
            fake.requests().iter().any(|request| {
                request.path.ends_with("/messages")
                    && request
                        .body
                        .as_ref()
                        .is_some_and(|body| body["content"] == "https://discord.gg/abc")
            })
        })
        .await;
    assert!(arrived);
}
