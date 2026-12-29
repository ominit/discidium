use serde_json::json;

use super::super::tests::{event, message, ready, ready_cache, user};
use super::*;

#[test]
fn only_preview_readable_conversations() {
    let mut cache = ready_cache();
    let guild = GuildId::new(100);
    let general = ChannelId::new(111);
    assert!(!cache.can_preview(general), "unknown guild roles");
    assert!(cache.can_preview(ChannelId::new(200)));
    cache.guilds.get_mut(&guild).unwrap().owner_id = Some(UserId::new(1));
    assert!(cache.can_preview(general));
    for id in [110, 112, 999] {
        assert!(!cache.can_preview(ChannelId::new(id)));
    }
    cache.apply(&event(
        "USER_REQUIRED_ACTION_UPDATE",
        &json!({"required_action":"REQUIRE_VERIFIED_PHONE"}),
    ));
    assert!(!cache.can_preview(general));
    assert!(!cache.can_preview(ChannelId::new(200)));
}

#[test]
fn eviction_keeps_messages_from_the_gateway_and_channels_we_opened() {
    let mut cache = ready_cache();
    let live = message("101", "200", &user("2", "friend"), "new");
    cache.apply(&event("MESSAGE_CREATE", &live));
    let direct = ChannelId::new(200);
    let opened = ChannelId::new(201);
    let page = vec![
        serde_json::from_value(live).unwrap(),
        serde_json::from_value(message("100", "200", &user("2", "friend"), "old")).unwrap(),
    ];
    cache.begin_preview(direct);
    cache.remember_preview(direct, &page);
    cache.merge_history(direct, page, false);
    cache.begin_preview(opened);
    cache.merge_history(opened, vec![], true);
    assert!(cache.take_preview(opened));
    for i in 0..KEEP {
        cache.begin_preview(ChannelId::new(1000 + i as u64));
    }
    assert_eq!(cache.previews.len(), KEEP);
    let left = cache.messages(direct).unwrap();
    assert!(!left.history_loaded);
    assert!(left.needs_refresh());
    assert!(!cache.can_ack_visible(direct));
    assert_eq!(left.entries().len(), 1);
    assert!(left.get(MessageId::new(101)).is_some());
    assert!(cache.messages(opened).unwrap().history_loaded);
}

#[test]
fn ready_preserves_the_preview_budget_without_evicting_a_visited_chat() {
    let mut cache = ready_cache();
    let direct = ChannelId::new(200);
    let opened = ChannelId::new(201);
    for channel in [direct, opened] {
        let row = message("1", &channel.to_string(), &user("2", "friend"), "fetched");
        let page = vec![serde_json::from_value(row).unwrap()];
        cache.begin_preview(channel);
        cache.remember_preview(channel, &page);
        cache.merge_history(channel, page, true);
    }
    cache.visit_chat(opened);
    cache.apply(&ready());
    assert_eq!(cache.previews.len(), 1);
    assert!(cache.history_stale(direct));
    assert!(cache.start_history(opened, true).is_none());
    for id in 0..KEEP {
        cache.begin_preview(ChannelId::new(1000 + id as u64));
    }
    assert!(cache.messages(direct).is_none());
    assert_eq!(cache.messages(opened).unwrap().entries().len(), 1);
    assert!(cache.start_history(opened, false).is_some());
}
