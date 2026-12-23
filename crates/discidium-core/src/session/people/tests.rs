use discidium_replay::{FakeDiscord, Recording};
use serde_json::{Value, json};

use super::super::tests::{WAIT, connected};
use super::*;

fn asked(fake: &FakeDiscord) -> Vec<Value> {
    fake.sent()
        .into_iter()
        .filter(|payload| payload["op"] == 8)
        .map(|payload| payload["d"].clone())
        .collect()
}

#[tokio::test]
async fn a_bot_asks_its_servers_only_for_the_last_name_typed() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    fake.respond("GET", "/applications/@me", 200, json!({"flags": 0}));
    let (session, _events) = connected(&fake, AccountKind::Bot).await;
    drop(session.find_people("gr"));
    let _search = session.find_people(" Tur ").unwrap();
    let servers = session.cache().guilds().count();
    assert!(
        fake.wait_until(WAIT, |fake| asked(fake).len() >= servers)
            .await,
        "never asked"
    );
    let asked = asked(&fake);
    assert_eq!(asked.len(), servers);
    assert!(asked.iter().all(|ask| ask["query"] == "tur"));
}

#[tokio::test]
async fn a_user_account_never_asks_every_server() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, _events) = connected(&fake, AccountKind::User).await;
    assert!(session.find_people("tur").is_none());
}
