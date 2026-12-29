use discidium_replay::{FakeDiscord, Recording};
use serde_json::json;

use super::super::tests::{WAIT, connected, wait_for};
use super::*;

const GENERAL: ChannelId = ChannelId::new(2101);
const NEWS: ChannelId = ChannelId::new(2103);
const NEWS_PATH: &str = "/channels/2103/messages?limit=50";

#[tokio::test]
async fn opening_while_hover_history_is_in_flight_reuses_the_first_page() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    let path = "/channels/2101/messages?limit=50";
    assert!(session.prefetch_history(GENERAL));
    assert!(!session.prefetch_history(ChannelId::new(5000)));
    session.open_history(GENERAL);
    assert!(session.history_loading(GENERAL));
    wait_for(
        &mut events,
        |event| matches!(event, ClientEvent::HistoryLoaded { channel } if *channel == GENERAL),
    )
    .await;
    session.open_history(GENERAL);
    assert!(!session.prefetch_history(GENERAL));
    assert!(!session.history_loading(GENERAL));
    assert_eq!(fake.requests().iter().filter(|r| r.path == path).count(), 1);
}

#[tokio::test]
async fn a_failed_hover_is_silent_and_does_not_prevent_a_real_visit() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    fake.respond("GET", NEWS_PATH, 403, json!({"message":"Forbidden"}));
    fake.respond("GET", NEWS_PATH, 200, json!([]));
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    assert!(session.prefetch_history(NEWS));
    tokio::time::timeout(WAIT, async {
        while session.history_loading(NEWS) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    session.open_history(NEWS);
    wait_for(&mut events, |event| {
        assert!(!matches!(event, ClientEvent::HistoryFailed { .. }));
        matches!(event, ClientEvent::HistoryLoaded { channel } if *channel == NEWS)
    })
    .await;
    assert_eq!(
        fake.requests()
            .iter()
            .filter(|r| r.path == NEWS_PATH)
            .count(),
        2
    );
}

#[tokio::test]
async fn clicking_before_a_hover_fails_shows_the_error_in_that_channel() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    fake.respond("GET", NEWS_PATH, 403, json!({"message":"Forbidden"}));
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    assert!(session.prefetch_history(NEWS));
    session.open_history(NEWS);
    wait_for(
        &mut events,
        |event| matches!(event, ClientEvent::HistoryFailed { channel, .. } if *channel == NEWS),
    )
    .await;
    assert!(!session.history_loading(NEWS));
}
