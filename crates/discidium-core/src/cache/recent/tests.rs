use serde_json::json;

use super::super::tests::{event, message, ready, ready_cache, user};
use super::*;

const DM: ChannelId = ChannelId::new(200);

fn known() -> Cache {
    let mut cache = ready_cache();
    let author = user("2", "friend");
    let rows = (1..=120)
        .map(|i| serde_json::from_value(message(&i.to_string(), "200", &author, "old")).unwrap())
        .collect();
    cache.visit_chat(DM);
    cache.merge_history(DM, rows, true);
    cache
}

#[test]
fn reconnect_keeps_a_recent_page_then_replaces_it_without_losing_live_arrivals() {
    let mut cache = known();
    cache.apply(&ready());
    let history = cache.messages(DM).unwrap();
    assert!(history.needs_refresh());
    assert!(!history.history_loaded);
    assert_eq!(history.entries().len(), TAIL);
    assert_eq!(history.oldest_sent(), Some(MessageId::new(71)));
    let author = user("2", "friend");
    cache.apply(&event(
        "MESSAGE_CREATE",
        &message("130", "200", &author, "live"),
    ));
    let updated = serde_json::from_value(message("120", "200", &author, "edited")).unwrap();
    cache.merge_history(DM, vec![updated], true);
    let history = cache.messages(DM).unwrap();
    assert!(history.history_loaded && !history.needs_refresh());
    assert_eq!(history.entries().len(), 2);
    assert_eq!(history.entries()[0].message.content, "edited");
    assert_eq!(history.entries()[1].message.content, "live");
}

#[test]
fn different_accounts_deleted_channels_and_old_search_windows_start_cold() {
    for (id, channels) in [("9", json!([{"id":"200","type":1}])), ("1", json!([]))] {
        let mut cache = known();
        cache.apply(&event("READY", &json!({
            "user": user(id, "account"), "session_id":"other", "guilds":[], "private_channels":channels
        })));
        assert!(cache.messages(DM).is_none());
    }
    let mut cache = known();
    cache.show_around(DM, vec![]);
    cache.apply(&ready());
    assert!(cache.messages(DM).is_none());
}

#[test]
fn a_passive_notice_invalidates_only_when_a_newer_message_is_missing() {
    let mut cache = known();
    let notify = |cache: &mut Cache, id: &str| {
        cache.apply(&event(
            "PASSIVE_UPDATE_V2",
            &json!({
                "guild_id":"100","updated_channels":[{"id":"200","last_message_id":id}]
            }),
        ));
    };
    notify(&mut cache, "120");
    assert!(cache.messages(DM).unwrap().history_loaded);
    notify(&mut cache, "121");
    let history = cache.messages(DM).unwrap();
    assert!(!history.history_loaded && history.needs_refresh());
    assert_eq!(history.entries().len(), 120);
}

#[test]
fn refreshing_a_gap_keeps_older_pages_only_when_the_histories_overlap() {
    for (first, expected_oldest) in [(110, 1), (150, 150)] {
        let mut cache = known();
        cache.messages.get_mut(&DM).unwrap().invalidate();
        let author = user("2", "friend");
        let page = (first..first + 50)
            .rev()
            .map(|id| {
                serde_json::from_value(message(&id.to_string(), "200", &author, "fresh")).unwrap()
            })
            .collect();
        cache.merge_history(DM, page, false);
        let history = cache.messages(DM).unwrap();
        assert_eq!(history.oldest_sent(), Some(MessageId::new(expected_oldest)));
        assert_eq!(history.reached_start, expected_oldest == 1);
        assert_eq!(
            history.get(MessageId::new(first)).unwrap().message.content,
            "fresh"
        );
    }
}
