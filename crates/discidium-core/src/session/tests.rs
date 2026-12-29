use std::time::Duration;

use discidium_replay::{FakeDiscord, ReceivedRequest, Recording};
use serde_json::json;

use super::*;
use crate::MessageState;

mod network;

pub const WAIT: Duration = Duration::from_secs(5);

pub fn config(fake: &FakeDiscord, kind: AccountKind) -> SessionConfig {
    let mut config = SessionConfig::new(Account {
        kind,
        token: "token".to_owned(),
    });
    config.endpoints.api = fake.api_url();
    config.endpoints.gateway = fake.gateway_url();
    config.compress = false;
    config
}

pub async fn wait_for(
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

pub async fn connected(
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
async fn listening_late_still_says_it_is_connected() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, _events) = connected(&fake, AccountKind::User).await;
    assert!(matches!(
        session.subscribe().try_recv(),
        Ok(ClientEvent::Connection(ConnectionState::Connected))
    ));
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
    assert_eq!(guilds, ["Rust Corner", "Game Night", "Book Club"]);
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
    let nonce = session.send_message(channel, "hello".to_owned(), None);
    let pending = session.cache().messages(channel).cloned().unwrap();
    assert_eq!(pending.entries().back().unwrap().message.id, nonce);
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
        messages.entries().front().unwrap().state,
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
    session.send_message(channel, "hello".to_owned(), None);
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::SendFailed { .. })
    })
    .await;
    let messages = session.cache().messages(channel).cloned().unwrap();
    let entry = messages.entries().back().unwrap();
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
        while session
            .cache()
            .channel(channel)
            .and_then(|channel| channel.last_message_id)
            != Some(MessageId::new(3006))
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

#[tokio::test]
async fn replies_edits_and_deletes() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    let channel = ChannelId::new(2101);
    session.load_history(channel);
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::HistoryLoaded { .. })
    })
    .await;

    let nonce = session.send_message(
        channel,
        "agreed".to_owned(),
        Some(ReplyTo {
            message: MessageId::new(3005),
            ping: false,
        }),
    );
    let ClientEvent::MessageSent { id, .. } = wait_for(
        &mut events,
        |event| matches!(event, ClientEvent::MessageSent { nonce: sent, .. } if *sent == nonce),
    )
    .await
    else {
        unreachable!()
    };
    let reply = fake
        .requests()
        .into_iter()
        .find(|request| request.method == "POST" && request.path.ends_with("/messages"))
        .unwrap();
    let body = reply.body.unwrap();
    assert_eq!(body["message_reference"]["message_id"], "3005");
    assert_eq!(body["allowed_mentions"]["replied_user"], false);

    let sent = session.cache().messages(channel).cloned().unwrap();
    let entry = sent
        .entries()
        .iter()
        .find(|entry| entry.message.id == id)
        .unwrap();
    assert_eq!(
        entry
            .message
            .referenced_message
            .as_ref()
            .map(|m| m.content.as_str()),
        Some("<@1000> Ship it. The borrow checker already reviewed it.")
    );

    session.edit_message(channel, id, "agreed, mostly".to_owned());
    wait_for(
        &mut events,
        |event| matches!(event, ClientEvent::Gateway(event) if event.name() == "MESSAGE_UPDATE"),
    )
    .await;
    let edited = session.cache().messages(channel).cloned().unwrap();
    let entry = edited
        .entries()
        .iter()
        .find(|entry| entry.message.id == id)
        .unwrap();
    assert_eq!(entry.message.content, "agreed, mostly");
    assert!(entry.message.edited_timestamp.is_some());

    session.delete_message(channel, id);
    wait_for(
        &mut events,
        |event| matches!(event, ClientEvent::Gateway(event) if event.name() == "MESSAGE_DELETE"),
    )
    .await;
    let left = session.cache().messages(channel).cloned().unwrap();
    assert!(left.entries().iter().all(|entry| entry.message.id != id));
}

#[tokio::test]
async fn reports_failed_actions() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    fake.respond(
        "DELETE",
        "/channels/2101/messages/3004",
        403,
        json!({"message": "Missing Permissions", "code": 50013}),
    );
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    session.delete_message(ChannelId::new(2101), MessageId::new(3004));
    let event = wait_for(&mut events, |event| {
        matches!(event, ClientEvent::RequestFailed { .. })
    })
    .await;
    assert!(
        matches!(event, ClientEvent::RequestFailed { error, .. } if error.contains("Missing Permissions"))
    );
}

#[tokio::test]
async fn reports_a_ready_it_cannot_read() {
    let recording = Recording {
        entries: vec![discidium_replay::Entry::GatewayReceived {
            payload: json!({"op": 0, "t": "READY", "d": {"user": "not a user"}}),
        }],
    };
    let fake = FakeDiscord::start(&recording).await.unwrap();
    let session = Session::start(config(&fake, AccountKind::User)).unwrap();
    let mut events = session.subscribe();
    let event = wait_for(&mut events, |event| {
        matches!(
            event,
            ClientEvent::Connection(ConnectionState::Failed { .. })
        )
    })
    .await;
    assert!(
        matches!(event, ClientEvent::Connection(ConnectionState::Failed { reason }) if reason.contains("READY"))
    );
}

#[tokio::test]
async fn loads_who_reacted_once_and_follows_changes() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    let channel = ChannelId::new(2101);
    let message = MessageId::new(3005);
    session.load_history(channel);
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::HistoryLoaded { .. })
    })
    .await;
    let rocket = ReactionEmoji {
        id: None,
        name: Some("🚀".to_owned()),
        animated: false,
    };
    let names = || -> Option<Vec<String>> {
        session
            .cache()
            .reactors(channel, message, &rocket)
            .map(|users| users.iter().map(|user| user.username.clone()).collect())
    };
    assert_eq!(names(), None);
    session.load_reactors(channel, message);
    session.load_reactors(channel, message);
    for _ in 0..2 {
        wait_for(&mut events, |event| {
            matches!(event, ClientEvent::ReactorsLoaded { .. })
        })
        .await;
    }
    assert_eq!(names().unwrap(), ["ada", "linus"]);
    session.load_reactors(channel, message);
    let change = json!({
        "channel_id": "2101", "message_id": "3005", "user_id": "1002",
        "emoji": {"id": null, "name": "🚀"},
    });
    fake.dispatch("MESSAGE_REACTION_ADD", change.clone());
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::Gateway(event) if matches!(event.as_ref(), Event::ReactionAdd(_)))
    })
    .await;
    assert_eq!(names().unwrap(), ["ada", "linus", "grace"]);
    fake.dispatch("MESSAGE_REACTION_REMOVE", change);
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::Gateway(event) if matches!(event.as_ref(), Event::ReactionRemove(_)))
    })
    .await;
    assert_eq!(names().unwrap(), ["ada", "linus"]);
    let asked = fake
        .requests()
        .iter()
        .filter(|request| request.path.contains("/reactions/"))
        .count();
    assert_eq!(asked, 2);
}

pub(super) fn sent(fake: &FakeDiscord, method: &str, path: &str) -> Vec<ReceivedRequest> {
    fake.requests()
        .into_iter()
        .filter(|request| request.method == method && request.path == path)
        .collect()
}

pub(super) async fn wait_sent(fake: &FakeDiscord, method: &str, path: &str) -> ReceivedRequest {
    assert!(
        fake.wait_until(WAIT, |fake| !sent(fake, method, path).is_empty())
            .await,
        "{method} {path} was never sent"
    );
    sent(fake, method, path).remove(0)
}
