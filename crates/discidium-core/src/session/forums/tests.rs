use discidium_replay::{FakeDiscord, ReceivedRequest, Recording};
use serde_json::{Value, json};

use super::*;
use crate::session::tests::{WAIT, connected, sent, wait_for};

const FORUM: ChannelId = ChannelId::new(2104);
const SEARCH: &str = "/channels/2104/threads/search?archived=false&sort_by=last_message_time&sort_order=desc&limit=25&offset=0";
const ACTIVE: &str = "/guilds/2000/threads/active";

async fn loaded(events: &mut UnboundedReceiver<ClientEvent>) {
    wait_for(
        events,
        |event| matches!(event, ClientEvent::ForumLoaded { channel } if *channel == FORUM),
    )
    .await;
}

async fn answering(
    status: u16,
    body: Value,
) -> (FakeDiscord, Session, UnboundedReceiver<ClientEvent>) {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    fake.respond("GET", SEARCH, status, body);
    let (session, events) = connected(&fake, AccountKind::User).await;
    let recorded = Endpoint::ForumPosts { channel: FORUM };
    session.request(recorded).await.unwrap();
    (fake, session, events)
}

fn shown(session: &Session) -> usize {
    let cache = session.cache();
    cache.active_threads(cache.channel(FORUM).unwrap()).len()
}

fn since_connecting(fake: &FakeDiscord) -> (Vec<Value>, Vec<ReceivedRequest>) {
    let commands = fake.sent().into_iter();
    let commands = commands.filter(|sent| sent["op"] != 1 && sent["op"] != 40);
    (commands.collect(), fake.requests())
}

#[tokio::test]
async fn prefetching_only_reads_the_posts() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    let (commands, before) = since_connecting(&fake);
    let unread = session.cache().unread_since(FORUM);
    session.prefetch_forum(FORUM);
    session.prefetch_forum(FORUM);
    loaded(&mut events).await;
    assert_eq!(shown(&session), 2);
    let (commands_after, requests) = since_connecting(&fake);
    let new: Vec<_> = requests.iter().skip(before.len()).collect();
    assert_eq!(new.len(), 1);
    assert_eq!(new[0].method, "GET");
    assert_eq!(new[0].path, SEARCH);
    assert_eq!(commands_after, commands);
    assert_eq!(session.cache().unread_since(FORUM), unread);
}

#[tokio::test]
async fn opening_uses_the_prefetched_posts() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    session.prefetch_forum(FORUM);
    session.load_forum(FORUM);
    loaded(&mut events).await;
    session.load_forum(FORUM);
    session.load_history(ChannelId::new(2101));
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::HistoryLoaded { .. })
    })
    .await;
    assert_eq!(sent(&fake, "GET", SEARCH).len(), 1);
}

#[tokio::test]
async fn a_failed_prefetch_stays_quiet_until_the_forum_opens() {
    let refusal = json!({"message": "Missing Access", "code": 50001});
    let (fake, session, mut events) = answering(403, refusal).await;
    session.prefetch_forum(FORUM);
    assert!(
        fake.wait_until(WAIT, |fake| sent(fake, "GET", SEARCH).len() == 2)
            .await
    );
    session.load_history(ChannelId::new(2101));
    let first = wait_for(&mut events, |event| {
        matches!(
            event,
            ClientEvent::HistoryLoaded { .. }
                | ClientEvent::RequestFailed { .. }
                | ClientEvent::ForumLoaded { .. }
        )
    })
    .await;
    assert!(matches!(first, ClientEvent::HistoryLoaded { .. }));
    assert!(!session.cache().forum_loaded(FORUM));

    session.load_forum(FORUM);
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::RequestFailed { action, .. } if action == "load the forum posts")
    })
    .await;
    loaded(&mut events).await;
}

#[tokio::test]
async fn an_answer_without_posts_is_a_failure() {
    let busy = json!({"message": "Index not yet available", "code": 110_000});
    for (status, body) in [(202, busy), (200, json!({"threads": [null]}))] {
        let (_fake, session, mut events) = answering(status, body).await;
        session.load_forum(FORUM);
        wait_for(&mut events, |event| {
            matches!(event, ClientEvent::RequestFailed { .. })
        })
        .await;
        assert!(session.cache().forum_failed(FORUM));
        assert!(!session.cache().forum_loaded(FORUM));
    }
}

#[tokio::test]
async fn prefetching_skips_what_opening_would_not_show() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    session.prefetch_forum(ChannelId::new(2101));
    session.prefetch_forum(ChannelId::new(9));
    let mut forum = session.cache().channel(FORUM).cloned().unwrap();
    forum.permission_overwrites = serde_json::from_value(json!([
        {"id": "2000", "type": 0, "allow": "1024", "deny": "65536"},
    ]))
    .unwrap();
    let me = json!({"guild_id": "2000", "user": {"id": "1000", "username": "you"}, "roles": []});
    let guild = json!({"id": "2000", "name": "Rust Corner", "owner_id": "1001"});
    fake.dispatch("GUILD_UPDATE", guild);
    fake.dispatch("GUILD_MEMBER_UPDATE", me);
    fake.dispatch("CHANNEL_UPDATE", serde_json::to_value(&forum).unwrap());
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::Gateway(event) if matches!(event.as_ref(), Event::ChannelUpdate(_)))
    })
    .await;
    assert!(session.cache().can_view(&forum));
    session.prefetch_forum(FORUM);
    session.load_history(ChannelId::new(2101));
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::HistoryLoaded { .. })
    })
    .await;
    let paths = fake.requests().into_iter().map(|request| request.path);
    let asked: Vec<String> = paths.filter(|path| path.contains("/threads")).collect();
    assert_eq!(asked, Vec::<String>::new());
}

#[tokio::test]
async fn a_bot_asks_once_for_the_whole_server() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    fake.respond("GET", ACTIVE, 200, json!({"threads": [], "members": []}));
    let (session, mut events) = connected(&fake, AccountKind::Bot).await;
    assert!(
        fake.wait_until(WAIT, |_| session.cache().channel(FORUM).is_some())
            .await
    );
    session.prefetch_forum(FORUM);
    session.load_forum(FORUM);
    loaded(&mut events).await;
    session.load_forum(FORUM);
    assert_eq!(sent(&fake, "GET", ACTIVE).len(), 1);
    assert!(sent(&fake, "GET", SEARCH).is_empty());
}
