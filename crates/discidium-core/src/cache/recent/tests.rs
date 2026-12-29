use serde_json::json;

use super::super::tests::{event, message, ready, ready_cache, user};
use super::*;

const DM: ChannelId = ChannelId::new(200);

fn page(channel: ChannelId, ids: std::ops::RangeInclusive<u64>) -> Vec<Message> {
    let mut row: Message = serde_json::from_value(message(
        "1",
        &channel.to_string(),
        &user("2", "friend"),
        "cached",
    ))
    .unwrap();
    ids.map(|id| {
        row.id = MessageId::new(id);
        row.clone()
    })
    .collect()
}

fn known() -> Cache {
    let mut cache = ready_cache();
    cache.visit_chat(DM);
    cache.merge_history(DM, page(DM, 1..=120), true);
    cache
}

#[test]
fn reconnect_keeps_fetched_pages_until_refresh_without_losing_live_arrivals() {
    let mut cache = known();
    cache.apply(&ready());
    let history = cache.messages(DM).unwrap();
    assert!(history.needs_refresh());
    assert!(!history.history_loaded);
    assert_eq!(history.entries().len(), 120);
    assert_eq!(history.oldest_sent(), Some(MessageId::new(1)));
    assert!(history.reached_start);
    assert!(!cache.can_ack_visible(DM));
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
fn different_accounts_deleted_channels_and_empty_search_windows_start_cold() {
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

#[test]
fn live_messages_do_not_bridge_a_gap_after_reconnect() {
    let mut cache = known();
    cache.apply(&ready());
    let author = user("2", "friend");
    let row = |id: u64| message(&id.to_string(), "200", &author, "live");
    for id in 130..=200 {
        cache.apply(&event("MESSAGE_CREATE", &row(id)));
    }
    let page = (151..=200)
        .rev()
        .map(|id| serde_json::from_value(row(id)).unwrap())
        .collect();
    cache.merge_history(DM, page, false);
    let history = cache.messages(DM).unwrap();
    assert_eq!(history.oldest_sent(), Some(MessageId::new(130)));
    assert_eq!(history.entries().len(), 71);
    assert!(!history.reached_start);
}

#[test]
fn voice_text_remains_visible_during_a_refresh_but_cannot_be_marked_read() {
    let mut cache = ready_cache();
    let channel = ChannelId::new(112);
    let row = message("50", "112", &user("2", "friend"), "previous");
    cache.merge_history(channel, vec![serde_json::from_value(row).unwrap()], true);
    assert!(cache.can_ack_visible(channel));
    cache.apply(&event(
        "PASSIVE_UPDATE_V2",
        &json!({
            "guild_id":"100","updated_channels":[{"id":"112","last_message_id":"51"}]
        }),
    ));
    assert!(!cache.can_preview(channel));
    assert!(!cache.can_ack_visible(channel));
    assert!(cache.history_stale(channel));
    assert_eq!(cache.messages(channel).unwrap().entries().len(), 1);
    cache.visit_chat(channel);
    let mut next = ready();
    let Event::Ready(data) = &mut next else {
        unreachable!()
    };
    data.guilds[0].owner_id = Some(UserId::new(1));
    cache.apply(&next);
    assert!(!cache.can_preview(channel));
    assert_eq!(cache.messages(channel).unwrap().entries().len(), 1);
}

#[test]
fn a_reset_discards_only_the_old_load() {
    for reconnect in [true, false] {
        let mut cache = known();
        let old = cache.start_history(DM, false).unwrap();
        if reconnect {
            cache.apply(&ready());
        } else {
            cache.reset_messages(DM);
        }
        let new = cache.start_history(DM, false).unwrap();
        assert!(cache.finish_history(DM, &old).is_none());
        assert!(cache.history_loading(DM));
        assert!(cache.finish_history(DM, &new).is_some());
    }
}

#[test]
fn ready_keeps_every_chat_at_the_per_channel_limit() {
    let channels: Vec<_> = (200..212)
        .map(|id| json!({"id": id.to_string(), "type": 1}))
        .collect();
    let login = event(
        "READY",
        &json!({
            "user": user("1", "me"), "session_id": "s", "private_channels": channels,
        }),
    );
    let mut cache = Cache::default();
    cache.apply(&login);
    let limit = u64::try_from(MESSAGES_PER_CHANNEL).unwrap();
    cache.merge_history(DM, page(DM, 1..=limit), true);
    for id in 201..212 {
        let chat = ChannelId::new(id);
        cache.visit_chat(chat);
        cache.merge_history(chat, page(chat, id..=id), false);
    }
    cache.apply(&login);
    let first = cache.messages(DM).unwrap();
    assert_eq!(first.entries().len(), MESSAGES_PER_CHANNEL);
    assert!(first.reached_start);
    for id in 200..212 {
        let chat = ChannelId::new(id);
        assert!(cache.history_stale(chat));
        assert!(
            cache
                .messages(chat)
                .unwrap()
                .get(MessageId::new(id))
                .is_some()
        );
        assert!(!cache.history_loading(chat));
    }
}

#[test]
fn a_second_ready_does_not_treat_live_arrivals_as_a_contiguous_page() {
    let mut cache = known();
    cache.apply(&ready());
    cache.apply(&event(
        "MESSAGE_CREATE",
        &message("150", "200", &user("2", "friend"), "live"),
    ));
    cache.apply(&ready());
    assert_eq!(cache.messages(DM).unwrap().entries().len(), 121);
    cache.merge_history(DM, page(DM, 150..=199), false);
    let refreshed = cache.messages(DM).unwrap();
    assert_eq!(refreshed.oldest_sent(), Some(MessageId::new(150)));
    assert!(!refreshed.reached_start);
    cache.merge_history(DM, page(DM, 100..=149), false);
    assert_eq!(cache.messages(DM).unwrap().entries().len(), 100);
}

#[test]
fn a_paged_back_window_survives_ready_until_the_latest_page_arrives() {
    let mut cache = ready_cache();
    let limit = u64::try_from(MESSAGES_PER_CHANNEL).unwrap();
    cache.merge_history(DM, page(DM, 51..=limit + 50), false);
    cache.merge_history(DM, page(DM, 1..=50), true);
    assert!(cache.messages(DM).unwrap().detached);
    cache.apply(&ready());
    assert!(cache.history_stale(DM));
    assert_eq!(
        cache.messages(DM).unwrap().entries().len(),
        MESSAGES_PER_CHANNEL
    );
    cache.merge_history(DM, page(DM, limit + 1..=limit + 50), false);
    let refreshed = cache.messages(DM).unwrap();
    assert!(!refreshed.reached_start && !refreshed.detached);
    assert_eq!(refreshed.oldest_sent(), Some(MessageId::new(limit + 1)));
    assert!(cache.can_ack_visible(DM));
}

#[test]
fn late_guild_create_restores_only_readable_channels_and_keeps_new_events() {
    let mut cache = ready_cache();
    let general = ChannelId::new(111);
    let rules = ChannelId::new(113);
    for channel in [general, rules] {
        cache.merge_history(channel, page(channel, 1..=3), true);
    }
    let login = event(
        "READY",
        &json!({
            "user": {"id": "1", "username": "bot", "bot": true},
            "session_id": "s", "guilds": [{"id": "100", "unavailable": true}],
        }),
    );
    cache.apply(&login);
    cache.apply(&login);
    assert!(cache.messages(general).is_none());
    cache.apply(&event(
        "MESSAGE_DELETE",
        &json!({"id":"1", "channel_id":"111"}),
    ));
    cache.apply(&event(
        "MESSAGE_CREATE",
        &message("4", "111", &user("2", "friend"), "live"),
    ));
    cache.apply(&event("GUILD_CREATE", &json!({
        "id": "100", "owner_id": "2",
        "members": [{"user": user("1", "bot"), "roles": []}],
        "roles": [{"id":"100", "name":"@everyone",
            "permissions": (Permissions::VIEW_CHANNEL.0 | Permissions::READ_MESSAGE_HISTORY.0).to_string()}],
        "channels": [
            {"id":"111","type":0},
            {"id":"113","type":0,"permission_overwrites":[
                {"id":"100","type":0,"allow":"0","deny":Permissions::READ_MESSAGE_HISTORY.0.to_string()}
            ]}
        ],
    })));
    assert!(cache.history_stale(general));
    let history = cache.messages(general).unwrap();
    assert!(
        history
            .entries()
            .iter()
            .map(|row| row.message.id.get())
            .eq(2..=4)
    );
    assert!(cache.messages(rules).is_none());
    assert!(cache.waiting_chats.is_empty());
}

#[test]
fn an_isolated_gateway_message_must_not_move_the_older_page_cursor() {
    let mut cache = known();
    cache.apply(&ready());
    cache.apply(&event(
        "MESSAGE_CREATE",
        &message("130", "200", &user("2", "friend"), "live"),
    ));
    cache.merge_history(DM, page(DM, 200..=249), false);
    let history = cache.messages(DM).unwrap();
    assert_eq!(history.oldest_sent(), Some(MessageId::new(200)));
    assert!(!history.reached_start);
}

fn bot_ready() -> Event {
    event(
        "READY",
        &json!({"user":{"id":"1","username":"bot","bot":true},"session_id":"bot"}),
    )
}

#[test]
fn bot_dms_survive_repeated_ready_and_a_checkpoint_before_metadata_arrives() {
    let mut cache = known();
    cache.apply(&bot_ready());
    let old = cache.begin_conversations(&[DM]);
    cache.apply(&event("MESSAGE_DELETE", &json!({"id":"1","channel_id":DM})));
    cache.apply(&event(
        "MESSAGE_CREATE",
        &message("121", "200", &user("1", "bot"), "live"),
    ));
    cache.apply(&bot_ready());
    assert!(!cache.finish_dm(&old, DM, None));
    assert!(!cache.finish_conversations(&old));
    assert!(cache.messages(DM).is_none());
    let bytes = cache.offline_snapshot().unwrap().encode().unwrap();
    let mut saved = Cache::from_offline(&bytes, UserId::new(1)).unwrap();
    saved.apply(&bot_ready());
    let batch = saved.begin_conversations(&[DM]);
    let channel = serde_json::from_value(json!({"id":DM,"type":1})).unwrap();
    assert!(saved.finish_dm(&batch, DM, Some(channel)));
    let history = saved.messages(DM).unwrap();
    assert!(history.needs_refresh() && !history.history_loaded);
    assert!(
        history
            .entries()
            .iter()
            .map(|row| row.message.id.get())
            .eq(2..=121)
    );
    assert!(!saved.can_ack_visible(DM));
}

#[test]
fn missing_inaccessible_or_deleted_bot_dms_cannot_be_restored_by_a_late_response() {
    for response in [
        None,
        Some(json!({"id":"201","type":1})),
        Some(json!({"id":DM,"type":0,"guild_id":"100"})),
    ] {
        let mut cache = known();
        cache.apply(&bot_ready());
        let batch = cache.begin_conversations(&[DM]);
        let channel = response.map(|value| serde_json::from_value(value).unwrap());
        assert!(!cache.finish_dm(&batch, DM, channel));
        assert!(cache.waiting_dms.is_empty());
        assert!(cache.channel(DM).is_none());
        assert!(cache.channel(ChannelId::new(201)).is_none());
    }

    let mut cache = known();
    cache.apply(&bot_ready());
    let batch = cache.begin_conversations(&[DM]);
    cache.apply(&event("CHANNEL_DELETE", &json!({"id":DM,"type":1})));
    let channel = serde_json::from_value(json!({"id":DM,"type":1})).unwrap();
    assert!(!cache.finish_dm(&batch, DM, Some(channel)));
    assert!(cache.channel(DM).is_none());
    assert!(cache.waiting_dms.is_empty());

    let mut cache = known();
    cache.apply(&bot_ready());
    cache.begin_conversations(&[]);
    cache.apply(&event("CHANNEL_CREATE", &json!({"id":DM,"type":1})));
    assert!(cache.messages(DM).is_none());
}

#[test]
fn incoming_bot_dm_restores_history_before_the_rest_response() {
    let mut cache = known();
    cache.set_bot_access(BotAccess {
        members: false,
        presences: false,
    });
    cache.apply(&bot_ready());
    let batch = cache.begin_conversations(&[DM]);
    cache.apply(&event(
        "MESSAGE_CREATE",
        &message("121", "200", &user("2", "friend"), "live"),
    ));
    assert_eq!(cache.messages(DM).unwrap().entries().len(), 121);
    assert!(cache.finish_dm(&batch, DM, None));
    assert_eq!(
        cache.channel(DM).unwrap().last_message_id,
        Some(MessageId::new(121))
    );
    assert!(cache.history_stale(DM));
}
