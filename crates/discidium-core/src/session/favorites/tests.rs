use discidium_replay::{FakeDiscord, Recording};
use serde_json::json;

use super::super::tests::{connected, wait_for};
use super::*;
use crate::AccountKind;

const PATH: &str = "/users/@me/settings-proto/2";

fn gif(name: &str) -> FavoriteGif {
    FavoriteGif {
        url: format!("https://example.com/{name}"),
        src: format!("https://example.com/{name}.webp"),
        video: false,
        width: 320,
        height: 240,
    }
}

fn urls(session: &Session) -> Vec<String> {
    session
        .cache()
        .favorite_gifs()
        .map(FavoriteGifs::newest_first)
        .unwrap_or_default()
        .into_iter()
        .map(|gif| gif.url)
        .collect()
}

#[tokio::test]
async fn a_new_favorite_is_added_to_the_saved_ones() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let saved = FavoriteGifs::default().with(gif("old")).unwrap();
    fake.respond("GET", PATH, 200, json!({"settings": saved.to_proto()}));
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    session.load_favorite_gifs();
    session.set_gif_favorite(gif("new"), true);
    let changed = |event: &ClientEvent| matches!(event, ClientEvent::FavoriteGifsChanged);
    wait_for(&mut events, changed).await;
    wait_for(&mut events, changed).await;
    assert_eq!(
        urls(&session),
        ["https://example.com/new", "https://example.com/old"]
    );
    assert!(
        fake.wait_until(super::super::tests::WAIT, |fake| fake
            .requests()
            .iter()
            .any(|request| request.method == "PATCH" && request.path == PATH))
            .await
    );
    let requests = fake.requests();
    let loads = requests
        .iter()
        .filter(|request| request.method == "GET" && request.path == PATH);
    assert_eq!(loads.count(), 1);
    let sent = requests
        .iter()
        .find(|request| request.method == "PATCH")
        .and_then(|request| request.body.clone())
        .unwrap();
    assert_eq!(
        FavoriteGifs::from_proto(sent["settings"].as_str().unwrap()),
        Some(session.cache().favorite_gifs().cloned())
    );
}

#[tokio::test]
async fn a_favorite_discord_refuses_is_taken_back() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    fake.respond("PATCH", PATH, 400, json!({"message": "no", "code": 0}));
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    session.set_gif_favorite(gif("new"), true);
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::RequestFailed { .. })
    })
    .await;
    assert!(urls(&session).is_empty());
}

#[tokio::test]
async fn stale_favorites_refresh_before_use_and_clear_when_access_is_denied() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, _events) = connected(&fake, AccountKind::User).await;
    let saved = FavoriteGifs::default().with(gif("old")).unwrap();
    session.shared.cache_mut().set_favorite_gifs(saved);
    fake.respond("GET", PATH, 403, json!({"message":"Forbidden"}));
    let current = FavoriteGifs::default().with(gif("latest")).unwrap();
    fake.respond("GET", PATH, 200, json!({"settings": current.to_proto()}));

    assert!(load(&session.shared).await.is_err());
    assert!(urls(&session).is_empty());
    load(&session.shared).await.unwrap();
    assert_eq!(urls(&session), ["https://example.com/latest"]);
}
