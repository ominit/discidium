use discidium_model::{EmojiUses, FavoriteGif};
use discidium_replay::{FakeDiscord, Recording};
use serde_json::json;

use super::super::tests::{WAIT, connected, wait_for};
use super::*;

const PATH: &str = "/users/@me/settings-proto/2";

fn used(key: &str, at_ms: u64) -> EmojiUse {
    EmojiUse {
        key: key.to_owned(),
        used_in: UsedIn::Message,
        at_ms,
    }
}

fn settings(uses: &[EmojiUse]) -> String {
    let mut counted = EmojiUses::default();
    for used in uses {
        counted.track(used);
    }
    counted.to_proto(uses, now_ms())
}

fn frequent(session: &Session) -> Vec<String> {
    session
        .cache()
        .frequent_emoji(UsedIn::Message, now_ms())
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn count(fake: &FakeDiscord, method: &str) -> usize {
    let requests = fake.requests();
    let ours = requests
        .iter()
        .filter(|request| request.method == method && request.path == PATH);
    ours.count()
}

async fn loaded(fake: &FakeDiscord) -> Session {
    let (session, mut events) = connected(fake, AccountKind::User).await;
    session.load_emoji_uses();
    session.load_emoji_uses();
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::EmojiUsesChanged)
    })
    .await;
    session
}

#[tokio::test]
async fn new_uses_are_added_to_the_saved_ones_and_saved_once_a_day() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let now = now_ms();
    let saved = settings(&[used("skull", now), used("fire", now), used("fire", now)]);
    fake.respond("GET", PATH, 200, json!({ "settings": saved }));
    let session = loaded(&fake).await;
    assert_eq!(frequent(&session), ["fire", "skull"]);
    assert_eq!(count(&fake, "GET"), 1);

    for _ in 0..3 {
        session.note_emoji(vec!["skull".to_owned()], UsedIn::Message);
    }
    assert_eq!(frequent(&session), ["skull", "fire"]);
    let wait = until_due(&session.shared).unwrap();
    assert!(wait > Duration::from_hours(23), "{wait:?}");
    assert_eq!(count(&fake, "PATCH"), 0);

    save(&session.shared).await.unwrap();
    assert_eq!(count(&fake, "PATCH"), 1);
    assert_eq!(frequent(&session), ["skull", "fire"]);
    assert_eq!(until_due(&session.shared), None);
    save(&session.shared).await.unwrap();
    assert_eq!(count(&fake, "PATCH"), 1, "nothing is left to save");
}

#[tokio::test]
async fn a_change_made_elsewhere_is_kept() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let session = loaded(&fake).await;
    session.note_emoji(vec!["wave".to_owned()], UsedIn::Message);
    save(&session.shared).await.unwrap();
    session.note_emoji(vec!["skull".to_owned()], UsedIn::Message);
    session.set_gif_favorite(
        FavoriteGif {
            url: "https://example.com/cat".to_owned(),
            src: "https://example.com/cat.webp".to_owned(),
            video: false,
            width: 1,
            height: 1,
        },
        true,
    );
    assert!(
        fake.wait_until(WAIT, |fake| count(fake, "PATCH") == 2)
            .await
    );
    let _turn = session.shared.frecency.lock().await;
    save(&session.shared).await.unwrap();
    assert_eq!(count(&fake, "PATCH"), 4, "the outdated save is sent again");
    let mut keys = frequent(&session);
    keys.sort();
    assert_eq!(keys, ["skull", "wave"]);
}

#[tokio::test]
async fn unsaved_uses_survive_a_restart() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let session = loaded(&fake).await;
    session.note_emoji(vec!["wave".to_owned()], UsedIn::Message);
    let kept = session.cache().kept_emoji_uses();

    let (next, _events) = connected(&fake, AccountKind::User).await;
    next.restore_emoji_uses(kept.clone());
    next.restore_emoji_uses(kept);
    assert_eq!(frequent(&next), ["wave"]);
    save(&next.shared).await.unwrap();
    assert_eq!(count(&fake, "PATCH"), 1);
}

#[tokio::test]
async fn bots_count_on_this_computer_only() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, _events) = connected(&fake, AccountKind::Bot).await;
    session.load_emoji_uses();
    session.note_emoji(vec!["wave".to_owned()], UsedIn::Message);
    assert_eq!(frequent(&session), ["wave"]);
    assert_eq!(until_due(&session.shared), None);
    assert_eq!(count(&fake, "GET") + count(&fake, "PATCH"), 0);

    let kept = session.cache().kept_emoji_uses();
    let (next, _events) = connected(&fake, AccountKind::Bot).await;
    next.restore_emoji_uses(kept);
    assert_eq!(frequent(&next), ["wave"]);
}
