use serde_json::{Value, json};

use super::super::tests::{event, ready_cache};
use super::*;

const DM: ChannelId = ChannelId::new(200);
const GROUP: ChannelId = ChannelId::new(201);
const FRIEND: UserId = UserId::new(2);

fn me(cache: &Cache) -> UserId {
    cache.me().unwrap().id
}

fn rings(message: &str, ringing: &[(UserId, UserId)]) -> Value {
    let ongoing: serde_json::Map<String, Value> = ringing
        .iter()
        .map(|(user, from)| (user.to_string(), json!(from)))
        .collect();
    json!({
        "channel_id": DM, "message_id": message, "region": "x",
        "ringing": ongoing.keys().collect::<Vec<_>>(), "ongoing_rings": ongoing,
    })
}

fn voice(user: UserId, session: &str, guild: Option<&str>, channel: Option<ChannelId>) -> Value {
    json!({"user_id": user, "session_id": session, "guild_id": guild, "channel_id": channel})
}

fn rung() -> Cache {
    let mut cache = ready_cache();
    let mut call = rings("50", &[(me(&cache), FRIEND)]);
    call["voice_states"] = json!([voice(FRIEND, "theirs", None, Some(DM))]);
    cache.apply(&event("CALL_CREATE", &call));
    cache
}

#[test]
fn rings_until_someone_stops_it_or_the_call_ends() {
    let mut cache = rung();
    assert!(cache.is_ringing_me(DM));
    assert!(!cache.is_ringing_me(GROUP));
    assert_eq!(cache.in_voice(DM), BTreeSet::from([FRIEND]));

    cache.apply(&event("CALL_UPDATE", &rings("50", &[])));
    assert!(!cache.is_ringing_me(DM));
    assert_eq!(cache.in_voice(DM), BTreeSet::from([FRIEND]));

    let ring = [(me(&cache), FRIEND)];
    cache.apply(&event("CALL_UPDATE", &rings("50", &ring)));
    assert!(cache.is_ringing_me(DM));

    cache.apply(&event("CALL_DELETE", &json!({"channel_id": DM})));
    assert!(cache.call(DM).is_none());
    assert!(cache.in_voice(DM).is_empty());
}

#[test]
fn answering_anywhere_stops_the_ringing_before_discord_says_so() {
    let mut cache = rung();
    let me = me(&cache);
    cache.apply(&event(
        "VOICE_STATE_UPDATE",
        &voice(me, "phone", None, Some(DM)),
    ));
    assert!(!cache.is_ringing_me(DM));
}

#[test]
fn a_blocked_person_cannot_ring() {
    let mut cache = rung();
    cache.apply(&event(
        "RELATIONSHIP_ADD",
        &json!({"id": FRIEND, "type": 2}),
    ));
    assert!(!cache.is_ringing_me(DM));
    assert!(!cache.can_call(cache.channel(DM).unwrap()));
}

#[test]
fn late_news_about_a_finished_call_does_not_bring_it_back() {
    let mut cache = rung();
    let ring = [(me(&cache), FRIEND)];
    cache.apply(&event("CALL_DELETE", &json!({"channel_id": DM})));
    cache.apply(&event("CALL_UPDATE", &rings("50", &ring)));
    cache.apply(&event("CALL_DELETE", &json!({"channel_id": DM})));
    assert!(cache.call(DM).is_none());

    cache.apply(&event("CALL_CREATE", &rings("51", &ring)));
    assert!(cache.is_ringing_me(DM));
}

#[test]
fn an_update_can_come_before_the_call_and_events_can_repeat() {
    let mut cache = ready_cache();
    let ring = [(me(&cache), FRIEND)];
    cache.apply(&event("CALL_UPDATE", &rings("50", &ring)));
    assert!(cache.is_ringing_me(DM));
    let joined = voice(FRIEND, "theirs", None, Some(DM));
    for _ in 0..2 {
        cache.apply(&event("VOICE_STATE_UPDATE", &joined));
        cache.apply(&event("CALL_CREATE", &rings("50", &ring)));
    }
    assert_eq!(cache.calls().count(), 1);
    assert_eq!(cache.in_voice(DM), BTreeSet::from([FRIEND]));
}

#[test]
fn an_outage_keeps_the_call_but_stops_the_ringing() {
    let mut cache = rung();
    cache.apply(&event(
        "CALL_DELETE",
        &json!({"channel_id": DM, "unavailable": true}),
    ));
    assert!(cache.call(DM).unwrap().unavailable);
    assert!(!cache.is_ringing_me(DM));
    cache.apply(&event("CALL_UPDATE", &rings("50", &[])));
    assert!(!cache.call(DM).unwrap().unavailable);
}

#[test]
fn follows_people_from_one_call_to_another() {
    let mut cache = rung();
    let mut go = |session: &str, guild: Option<&str>, channel: Option<ChannelId>| {
        cache.apply(&event(
            "VOICE_STATE_UPDATE",
            &voice(FRIEND, session, guild, channel),
        ));
        (cache.in_voice(DM).len(), cache.in_voice(GROUP).len())
    };
    assert_eq!(go("theirs", None, Some(GROUP)), (0, 1));
    assert_eq!(go("theirs", Some("100"), Some(ChannelId::new(112))), (0, 0));
    assert_eq!(go("theirs", None, Some(DM)), (1, 0));
    assert_eq!(go("phone", None, Some(DM)), (1, 0));
    assert_eq!(go("theirs", None, None), (1, 0));
    assert_eq!(go("phone", None, None), (0, 0));
}

#[test]
fn a_new_session_starts_without_old_calls() {
    let mut cache = rung();
    let ready = json!({"session_id": "new", "user": {"id": "1", "username": "me"}});
    cache.apply(&event("READY", &ready));
    assert_eq!(cache.calls().count(), 0);
    assert!(cache.in_voice(DM).is_empty());
}

#[test]
fn a_closed_conversation_takes_its_call_with_it() {
    let mut cache = rung();
    cache.apply(&event("CHANNEL_DELETE", &json!({"id": DM, "type": 1})));
    assert!(cache.call(DM).is_none());
}
