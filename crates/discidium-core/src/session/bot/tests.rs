use discidium_replay::{FakeDiscord, Recording};
use serde_json::{Value, json};

use super::super::tests::{WAIT, connected, wait_for};
use super::*;
use crate::AccountKind;

async fn intents(flags: Option<u64>) -> u64 {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    if let Some(flags) = flags {
        fake.respond("GET", "/applications/@me", 200, json!({ "flags": flags }));
    }
    let (_session, _events) = connected(&fake, AccountKind::Bot).await;
    let sent = fake.sent();
    let identify = sent.iter().find(|payload| payload["op"] == 2).unwrap();
    identify["d"]["intents"].as_u64().unwrap()
}

#[tokio::test]
async fn only_asks_for_what_the_bot_may_see() {
    let both = MEMBERS_INTENT | PRESENCES_INTENT;
    assert_eq!(intents(Some((1 << 15) | (1 << 13))).await & both, both);
    assert_eq!(intents(Some(1 << 14)).await & both, MEMBERS_INTENT);
    assert_eq!(intents(Some(0)).await & both, 0);
    assert_eq!(intents(None).await & both, 0);
}

#[tokio::test]
async fn opening_a_server_asks_for_its_members_once() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    fake.respond("GET", "/applications/@me", 200, json!({"flags": 1 << 15}));
    let (session, _events) = connected(&fake, AccountKind::Bot).await;
    let guild = GuildId::new(2000);
    session.subscribe_members(guild, ChannelId::new(2101));
    session.subscribe_members(guild, ChannelId::new(2102));
    let asked = |fake: &FakeDiscord| -> Vec<Value> {
        fake.sent()
            .into_iter()
            .filter(|payload| payload["op"] == 8)
            .map(|payload| payload["d"].clone())
            .collect()
    };
    assert!(
        fake.wait_until(WAIT, |fake| !asked(fake).is_empty()).await,
        "never asked"
    );
    assert_eq!(
        asked(&fake),
        [json!({"guild_id": "2000", "query": "", "limit": 0, "presences": false})]
    );
}

#[tokio::test]
async fn brings_back_conversations_from_last_time() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    fake.respond(
        "GET",
        "/channels/777",
        200,
        json!({"id": "777", "type": 1, "recipients": [{"id": "1001", "username": "ada"}]}),
    );
    let (session, mut events) = connected(&fake, AccountKind::Bot).await;
    session.restore_conversations(vec![ChannelId::new(666), ChannelId::new(777)]);
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::ConversationRestored { channel } if channel.get() == 777)
    })
    .await;
    assert!(session.cache().channel(ChannelId::new(777)).is_some());
}
