use discidium_replay::{FakeDiscord, Recording};

use super::super::tests::{WAIT, connected, sent, wait_for, wait_sent};
use super::*;
use crate::AccountKind;

const GENERAL: ChannelId = ChannelId::new(2101);

#[tokio::test]
async fn joining_a_server_looks_at_the_invite_first() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, _events) = connected(&fake, AccountKind::User).await;
    session.join_invite("abc".to_owned());
    let joined = wait_sent(&fake, "POST", "/invites/abc").await;
    assert!(joined.body.unwrap()["session_id"].is_string());
    let looked = fake
        .requests()
        .iter()
        .position(|request| request.method == "GET" && request.path.starts_with("/invites/abc?"));
    assert!(looked.is_some());
}

#[tokio::test]
async fn viewing_old_history_does_not_mark_newer_messages_read() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, _events) = connected(&fake, AccountKind::User).await;
    {
        let mut message: discidium_model::Message = serde_json::from_value(json!({
            "id": "3900", "channel_id": "2101", "content": "new", "timestamp": "t",
            "author": {"id": "1001", "username": "ada"}
        }))
        .unwrap();
        let mut cache = session.shared.cache_mut();
        cache.confirm_sent(message.clone());
        message.id = MessageId::new(2900);
        cache.show_around(GENERAL, vec![message]);
    }
    assert!(!session.ack_visible(GENERAL));
    let unread = || {
        let cache = session.cache();
        cache.is_unread(cache.channel(GENERAL).unwrap())
    };
    assert!(unread());
    session.ack(GENERAL);
    wait_sent(&fake, "POST", "/channels/2101/messages/3900/ack").await;
    assert!(!unread());
}

#[tokio::test]
async fn an_ack_reuses_the_token_from_the_last_one() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, _events) = connected(&fake, AccountKind::User).await;
    let arrive = async |id: &str| {
        fake.dispatch(
            "MESSAGE_CREATE",
            json!({
                "id": id, "channel_id": "2101", "content": "new", "timestamp": "t",
                "author": {"id": "1001", "username": "ada"},
            }),
        );
        let last: MessageId = id.parse().unwrap();
        tokio::time::timeout(WAIT, async {
            while session
                .cache()
                .channel(GENERAL)
                .and_then(|channel| channel.last_message_id)
                != Some(last)
            {
                sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        session.ack(GENERAL);
        wait_sent(&fake, "POST", &format!("/channels/2101/messages/{id}/ack")).await
    };
    fake.respond(
        "POST",
        "/channels/2101/messages/3900/ack",
        200,
        json!({"token": "chained"}),
    );
    let first = arrive("3900").await.body.unwrap();
    assert_eq!(first["token"], Value::Null);
    assert_eq!(first["flags"], 1);
    assert!(first["last_viewed"].as_u64().unwrap() > 4000);
    tokio::time::timeout(WAIT, async {
        while session.shared.ack_token.lock().unwrap().is_none() {
            sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let second = arrive("3901").await.body.unwrap();
    assert_eq!(second["token"], "chained");
    assert_eq!(second.get("flags"), None);
}

#[tokio::test]
async fn typing_is_announced_after_a_moment_and_not_after_sending() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, _events) = connected(&fake, AccountKind::User).await;
    let typing = "/channels/2101/typing";
    session.start_typing(GENERAL);
    session.send_message(GENERAL, "quick".to_owned(), None);
    wait_sent(&fake, "POST", "/channels/2101/messages").await;
    let other = ChannelId::new(2102);
    session.start_typing(other);
    session.start_typing(other);
    wait_sent(&fake, "POST", "/channels/2102/typing").await;
    assert_eq!(sent(&fake, "POST", "/channels/2102/typing").len(), 1);
    assert!(sent(&fake, "POST", typing).is_empty());
}

#[tokio::test]
async fn invalid_pins_keep_cached_messages_but_lost_access_removes_them() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let path = "/channels/2101/messages/pins?limit=50";
    fake.respond("GET", path, 200, json!({"items": [{"message": null}]}));
    fake.respond("GET", path, 403, json!({"message": "Missing Access"}));
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    for attempt in 0..3 {
        session.load_pins(GENERAL);
        wait_for(
            &mut events,
            |event| matches!(event, ClientEvent::PinsLoaded { channel } if *channel == GENERAL),
        )
        .await;
        let cache = session.cache();
        assert_eq!(cache.pins_failed(GENERAL), attempt != 0);
        assert!(!cache.pins_need_refresh(GENERAL));
        if attempt < 2 {
            assert!(cache.pins(GENERAL).is_some_and(|pins| !pins.is_empty()));
        } else {
            assert!(cache.pins(GENERAL).is_none());
        }
        drop(cache);
    }
}

#[tokio::test]
async fn pins_load_and_change() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    session.load_pins(GENERAL);
    wait_for(
        &mut events,
        |event| matches!(event, ClientEvent::PinsLoaded { channel } if *channel == GENERAL),
    )
    .await;
    assert!(
        session
            .cache()
            .pins(GENERAL)
            .is_some_and(|pins| !pins.is_empty())
    );
    let message = MessageId::new(3005);
    session.set_pinned(GENERAL, message, true);
    wait_sent(&fake, "PUT", "/channels/2101/messages/pins/3005").await;
    session.set_pinned(GENERAL, message, false);
    wait_sent(&fake, "DELETE", "/channels/2101/messages/pins/3005").await;
}

#[test]
fn days_count_from_the_first_discord_day() {
    assert_eq!(days_since_epoch(DISCORD_EPOCH_MS), 0);
    assert_eq!(days_since_epoch(DISCORD_EPOCH_MS + 1), 1);
    assert_eq!(days_since_epoch(DISCORD_EPOCH_MS + DAY_MS + 1), 2);
}
