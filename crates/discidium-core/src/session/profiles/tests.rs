use discidium_replay::{FakeDiscord, Recording};
use serde_json::json;

use super::super::tests::{connected, wait_for};
use super::*;

fn asked(fake: &FakeDiscord, method: &str, path: &str) -> usize {
    fake.requests()
        .iter()
        .filter(|request| request.method == method && request.path.starts_with(path))
        .count()
}

async fn outcome(
    events: &mut UnboundedReceiver<ClientEvent>,
) -> (UserId, String, Option<SendFailure>) {
    let event = wait_for(events, |event| {
        matches!(event, ClientEvent::PersonMessaged { .. })
    })
    .await;
    let ClientEvent::PersonMessaged {
        user,
        content,
        failure,
    } = event
    else {
        unreachable!()
    };
    (user, content, failure)
}

#[tokio::test]
async fn messaging_someone_uses_the_conversation_you_have() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    session.message_person(UserId::new(1001), "hello".to_owned());
    let sent = outcome(&mut events).await;
    assert_eq!(sent, (UserId::new(1001), "hello".to_owned(), None));
    assert_eq!(asked(&fake, "POST", "/users/@me/channels"), 0);
    assert_eq!(asked(&fake, "POST", "/channels/5000/messages"), 1);
}

#[tokio::test]
async fn messaging_someone_new_opens_a_conversation_first() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    fake.respond(
        "POST",
        "/users/@me/channels",
        200,
        json!({"id": "8900", "type": 1, "recipients": [{"id": "1002", "username": "grace"}]}),
    );
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    session.message_person(UserId::new(1002), "hello".to_owned());
    assert_eq!(outcome(&mut events).await.2, None);
    assert_eq!(asked(&fake, "POST", "/channels/8900/messages"), 1);
    assert_eq!(
        session.cache().direct_channel(UserId::new(1002)),
        Some(ChannelId::new(8900))
    );
}

#[tokio::test]
async fn a_message_that_cannot_be_sent_says_why() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    fake.respond(
        "POST",
        "/channels/5000/messages",
        403,
        json!({"message": "Cannot send messages to this user", "code": 50007}),
    );
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    session.message_person(UserId::new(1001), "hello".to_owned());
    let failure = outcome(&mut events).await.2.unwrap();
    assert!(
        failure.error.contains("Cannot send messages"),
        "{failure:?}"
    );
    let (channel, nonce) = failure.pending.unwrap();
    assert_eq!(channel, ChannelId::new(5000));
    session.discard_unsent(nonce);
    let left = session
        .cache()
        .messages(channel)
        .is_some_and(|messages| messages.get(nonce).is_some());
    assert!(!left);
}

#[tokio::test]
async fn a_bot_reads_the_plain_user_and_never_the_profile() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    fake.respond("GET", "/applications/@me", 200, json!({"flags": 0}));
    let (session, mut events) = connected(&fake, AccountKind::Bot).await;
    let guild = Some(GuildId::new(2000));
    session.load_profile(UserId::new(1001), guild);
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::ProfileLoaded { .. })
    })
    .await;
    let profile = session.cache().profile(UserId::new(1001), guild).cloned();
    let profile = profile.unwrap();
    assert!(profile.banner_url(UserId::new(1001), guild, 512).is_some());
    assert!(profile.accent_color().is_some());
    assert_eq!(asked(&fake, "GET", "/users/1001/profile"), 0);
}

async fn open(session: &Session, events: &mut UnboundedReceiver<ClientEvent>, guild: u64) {
    session.load_profile(UserId::new(1001), Some(GuildId::new(guild)));
    wait_for(events, |event| {
        matches!(event, ClientEvent::ProfileLoaded { .. })
    })
    .await;
}

#[tokio::test]
async fn a_second_server_shows_the_known_profile_while_it_asks_once() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    let (ada, other) = (UserId::new(1001), Some(GuildId::new(4000)));
    open(&session, &mut events, 2000).await;
    session.load_profile(ada, other);
    let badges = session.cache().profile(ada, other).unwrap().badges.len();
    assert_eq!(badges, 3);
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::ProfileLoaded { .. })
    })
    .await;
    for guild in [2000, 4000, 2000] {
        session.load_profile(ada, Some(GuildId::new(guild)));
    }
    session.load_profile(UserId::new(1002), None);
    wait_for(
        &mut events,
        |event| matches!(event, ClientEvent::ProfileLoaded { user } if *user != ada),
    )
    .await;
    assert_eq!(asked(&fake, "GET", "/users/1001/profile"), 2);
}

#[tokio::test]
async fn a_profile_discord_refuses_to_show_is_forgotten() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    open(&session, &mut events, 2000).await;
    let path = fake.requests().into_iter().map(|request| request.path);
    let path = path.filter(|path| path.starts_with("/users/1001/profile"));
    let path = path.last().unwrap().replace("2000", "4000");
    let refusal = json!({"message": "Missing Access", "code": 50001});
    fake.respond("GET", &path, 403, refusal);
    open(&session, &mut events, 4000).await;
    for guild in [2000, 4000] {
        let guild = Some(GuildId::new(guild));
        assert!(session.cache().profile(UserId::new(1001), guild).is_none());
    }
}
