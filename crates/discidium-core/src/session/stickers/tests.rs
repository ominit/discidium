use discidium_replay::{FakeDiscord, Recording};
use serde_json::json;

use super::super::tests::{connected, wait_for};
use super::*;
use crate::AccountKind;

fn is_loaded(event: &ClientEvent) -> bool {
    matches!(event, ClientEvent::StickerPacksLoaded)
}

#[tokio::test]
async fn packs_are_asked_for_once_and_again_after_a_failure() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::Bot).await;
    let path = format!("/sticker-packs?locale={}", session.shared.locale);
    fake.respond("GET", &path, 500, json!({"message": "no", "code": 0}));
    let packs = json!({"sticker_packs": [
        {"id": "7300", "name": "Hello", "stickers": [{"id": "7301", "name": "Hi", "format_type": 3}]},
        {"name": "broken"},
    ]});
    fake.respond("GET", &path, 200, packs);
    session.load_sticker_packs();
    wait_for(&mut events, is_loaded).await;
    assert!(session.cache().sticker_packs().is_empty());

    session.load_sticker_packs();
    wait_for(&mut events, is_loaded).await;
    session.load_sticker_packs();
    let names: Vec<String> = session
        .cache()
        .sticker_packs()
        .iter()
        .map(|pack| pack.name.clone())
        .collect();
    assert_eq!(names, ["Hello"]);
}
