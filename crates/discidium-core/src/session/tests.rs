use std::time::Duration;

use discidium_model::GuildId;
use discidium_replay::{FakeDiscord, Recording};
use serde_json::json;

use super::*;
use crate::MessageState;

const WAIT: Duration = Duration::from_secs(5);

fn config(fake: &FakeDiscord, kind: AccountKind) -> SessionConfig {
    let mut config = SessionConfig::new(Account {
        kind,
        token: "token".to_owned(),
    });
    config.endpoints.api = fake.api_url();
    config.endpoints.gateway = fake.gateway_url();
    config.compress = false;
    config
}

async fn wait_for(
    events: &mut UnboundedReceiver<ClientEvent>,
    mut done: impl FnMut(&ClientEvent) -> bool,
) -> ClientEvent {
    tokio::time::timeout(WAIT, async {
        loop {
            let event = events.recv().await.unwrap();
            if done(&event) {
                return event;
            }
        }
    })
    .await
    .unwrap()
}

async fn connected(
    fake: &FakeDiscord,
    kind: AccountKind,
) -> (Session, UnboundedReceiver<ClientEvent>) {
    let session = Session::start(config(fake, kind)).unwrap();
    let mut events = session.subscribe();
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::Connection(ConnectionState::Connected))
    })
    .await;
    (session, events)
}

#[tokio::test]
async fn fills_the_cache_from_ready() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, _events) = connected(&fake, AccountKind::User).await;
    let cache = session.cache();
    assert_eq!(cache.me().map(|me| me.username.as_str()), Some("you"));
    let guilds: Vec<_> = cache
        .guilds()
        .filter_map(|guild| guild.name.clone())
        .collect();
    assert_eq!(guilds, ["Rust Corner", "Game Night"]);
    assert!(!cache.channel_entries(GuildId::new(2000)).is_empty());
    assert_eq!(cache.private_channels().len(), 2);
}

#[tokio::test]
async fn identifies_as_a_user_or_a_bot() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (_session, _events) = connected(&fake, AccountKind::User).await;
    let identify = fake
        .sent()
        .into_iter()
        .find(|payload| payload["op"] == 2)
        .unwrap();
    assert!(identify["d"]["capabilities"].is_u64());
    assert!(identify["d"]["intents"].is_null());

    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, _events) = connected(&fake, AccountKind::Bot).await;
    session.load_history(ChannelId::new(2101));
    assert!(
        fake.wait_until(WAIT, |fake| !fake.requests().is_empty())
            .await
    );
    let request = fake.requests().into_iter().next().unwrap();
    assert_eq!(request.authorization.as_deref(), Some("Bot token"));
    assert!(!session.capabilities().search);
}

#[tokio::test]
async fn loads_history_oldest_first() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    let channel = ChannelId::new(2101);
    session.load_history(channel);
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::HistoryLoaded { channel: loaded } if *loaded == channel)
    })
    .await;
    let messages = session.cache().messages(channel).cloned().unwrap();
    let ids: Vec<u64> = messages
        .entries()
        .iter()
        .map(|entry| entry.message.id.get())
        .collect();
    assert_eq!(ids, [3001, 3002, 3003, 3004, 3005]);
    assert!(messages.reached_start);
}

#[tokio::test]
async fn sends_a_message_and_confirms_it() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    let channel = ChannelId::new(2101);
    let nonce = session.send_message(channel, "hello".to_owned()).unwrap();
    let pending = session.cache().messages(channel).cloned().unwrap();
    assert_eq!(pending.entries().last().unwrap().message.id, nonce);
    wait_for(
        &mut events,
        |event| matches!(event, ClientEvent::MessageSent { nonce: sent, .. } if *sent == nonce),
    )
    .await;
    let request = fake
        .requests()
        .into_iter()
        .find(|request| request.method == "POST")
        .unwrap();
    assert_eq!(request.body.unwrap()["content"], "hello");
    let messages = session.cache().messages(channel).cloned().unwrap();
    assert_eq!(messages.entries().len(), 1);
    assert_eq!(
        messages.entries().first().unwrap().state,
        MessageState::Sent
    );
}

#[tokio::test]
async fn marks_a_rejected_message_as_failed() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    fake.respond(
        "POST",
        "/channels/2101/messages",
        403,
        json!({"message": "Missing Permissions", "code": 50013}),
    );
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    let channel = ChannelId::new(2101);
    session.send_message(channel, "hello".to_owned()).unwrap();
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::SendFailed { .. })
    })
    .await;
    let messages = session.cache().messages(channel).cloned().unwrap();
    let entry = messages.entries().last().unwrap();
    assert!(
        matches!(&entry.state, MessageState::Failed(error) if error.contains("Missing Permissions")),
        "{:?}",
        entry.state
    );
}

#[tokio::test]
async fn live_events_update_the_cache() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    fake.dispatch(
        "CHANNEL_CREATE",
        json!({"id": "2104", "type": 0, "name": "new-channel", "guild_id": "2000", "position": 3, "parent_id": "2100"}),
    );
    wait_for(
        &mut events,
        |event| matches!(event, ClientEvent::Gateway(event) if event.name() == "CHANNEL_CREATE"),
    )
    .await;
    assert!(
        session
            .cache()
            .channel_entries(GuildId::new(2000))
            .iter()
            .any(|entry| entry.channel.name.as_deref() == Some("new-channel"))
    );
}

#[test]
fn refuses_to_start_outside_a_runtime() {
    let config = SessionConfig::new(Account {
        kind: AccountKind::User,
        token: "t".to_owned(),
    });
    assert!(matches!(Session::start(config), Err(Error::NoRuntime)));
}

#[tokio::test]
async fn acks_channels_for_users_only() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    fake.respond(
        "POST",
        "/channels/2101/messages/3005/ack",
        200,
        json!({"token": null}),
    );
    let (session, _events) = connected(&fake, AccountKind::User).await;
    let channel = ChannelId::new(2101);
    fake.dispatch(
        "MESSAGE_CREATE",
        json!({"id": "3006", "channel_id": "2101", "author": {"id": "1001", "username": "ada"}, "content": "new", "timestamp": "t"}),
    );
    tokio::time::timeout(WAIT, async {
        while !session
            .cache()
            .channel(channel)
            .is_some_and(|channel| session.cache().is_unread(channel))
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    session.ack(channel);
    assert!(
        fake.wait_until(WAIT, |fake| fake
            .requests()
            .iter()
            .any(|request| request.path == "/channels/2101/messages/3006/ack"))
            .await
    );
    assert!(
        !session
            .cache()
            .is_unread(session.cache().channel(channel).unwrap())
    );

    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (bot, _events) = connected(&fake, AccountKind::Bot).await;
    bot.ack(channel);
    bot.load_history(channel);
    assert!(
        fake.wait_until(WAIT, |fake| !fake.requests().is_empty())
            .await
    );
    assert!(
        fake.requests()
            .iter()
            .all(|request| !request.path.ends_with("/ack"))
    );
}
