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
    assert!(session.cache().preview_waiting(ChannelId::new(5000)));
    assert!(!session.cache().preview_waiting(GENERAL));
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
    assert!(!session.ack_visible(NEWS));
}

fn dispatch(session: &Session, name: &str, data: serde_json::Value) {
    let raw = serde_json::value::to_raw_value(&data).unwrap();
    session
        .shared
        .cache_mut()
        .apply(&Event::parse(name, &raw).unwrap());
}

#[tokio::test]
async fn access_lost_after_opening_a_preview_ends_the_load() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    assert!(session.prefetch_history(GENERAL));
    session.open_history(GENERAL);
    dispatch(
        &session,
        "USER_REQUIRED_ACTION_UPDATE",
        json!({"required_action":"REQUIRE_VERIFIED_PHONE"}),
    );
    wait_for(
        &mut events,
        |event| matches!(event, ClientEvent::HistoryFailed { channel, .. } if *channel == GENERAL),
    )
    .await;
    assert!(!session.history_loading(GENERAL));
    assert!(!session.ack_visible(GENERAL));
}

#[tokio::test]
async fn deletes_during_a_preview_survive_the_history_response() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    assert!(session.prefetch_history(GENERAL));
    dispatch(
        &session,
        "MESSAGE_DELETE_BULK",
        json!({"channel_id":"2101","ids":["3001","3002"]}),
    );
    dispatch(
        &session,
        "MESSAGE_DELETE",
        json!({"channel_id":"2101","id":"3003"}),
    );
    wait_for(
        &mut events,
        |event| matches!(event, ClientEvent::HistoryLoaded { channel } if *channel == GENERAL),
    )
    .await;
    let exists = |id| {
        session
            .cache()
            .messages(GENERAL)
            .unwrap()
            .get(MessageId::new(id))
            .is_some()
    };
    assert!(!(3001..=3003).any(exists));
    assert!(exists(3004) && exists(3005));
    dispatch(
        &session,
        "MESSAGE_DELETE_BULK",
        json!({"channel_id":"2101","ids":["3004","3005"]}),
    );
    assert!(!exists(3004) && !exists(3005));
}

#[test]
fn unreadable_rows_do_not_cut_history_short() {
    let mut rows: Vec<_> = (1..50)
        .map(|id| {
            json!({
                "id":id.to_string(), "channel_id":"2101", "content":"message", "timestamp":"",
                "author":{"id":"1001","username":"ada"}
            })
        })
        .collect();
    rows.push(json!({"id":"broken"}));
    let (page, reached_start) = parse_page(&json!(rows).to_string()).unwrap();
    assert_eq!(page.len(), 49);
    assert!(!reached_start);
    assert!(parse_page("[{}]").is_err());
}

#[tokio::test]
async fn a_passive_update_during_prefetch_leaves_a_gap_until_the_next_load() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    assert!(session.prefetch_history(GENERAL));
    dispatch(
        &session,
        "PASSIVE_UPDATE_V2",
        json!({
            "guild_id":"2000","updated_channels":[{"id":"2101","last_message_id":"3999"}]
        }),
    );
    let loaded = |event: &ClientEvent| matches!(event, ClientEvent::HistoryLoaded { channel } if *channel == GENERAL);
    wait_for(&mut events, loaded).await;
    assert!(session.cache().history_stale(GENERAL));
    assert!(!session.ack_visible(GENERAL));
    session.open_history(GENERAL);
    wait_for(&mut events, loaded).await;
    assert!(!session.cache().history_stale(GENERAL));
    assert_eq!(
        fake.requests()
            .iter()
            .filter(|r| r.path == "/channels/2101/messages?limit=50")
            .count(),
        2
    );
}
