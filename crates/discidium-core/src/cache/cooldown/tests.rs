use serde_json::json;

use super::*;

const CHANNEL: ChannelId = ChannelId::new(20);

fn event(name: &str, data: &serde_json::Value) -> Event {
    let raw = RawValue::from_string(data.to_string()).unwrap();
    Event::parse(name, &raw).unwrap()
}

fn cache(everyone: Permissions) -> Cache {
    let mut cache = Cache::default();
    cache.apply(&event(
        "READY",
        &json!({
            "session_id": "s",
            "user": { "id": "1", "username": "me" },
            "guilds": [{
                "id": "10",
                "roles": [{ "id": "10", "permissions": everyone }],
                "members": [{ "user": { "id": "1", "username": "me" }, "roles": [] }],
                "channels": [{ "id": CHANNEL, "type": 0, "rate_limit_per_user": 30 }],
            }],
        }),
    ));
    cache
}

fn say(cache: &mut Cache, id: u64, author: &str) {
    cache.apply(&event(
        "MESSAGE_CREATE",
        &json!({
            "id": id.to_string(), "channel_id": CHANNEL, "content": "hi",
            "author": { "id": author, "username": "x" }, "timestamp": "",
        }),
    ));
}

fn left(cache: &Cache) -> Option<u64> {
    let until = cache.can_send_at(cache.channel(CHANNEL).unwrap())?;
    Some(until - crate::session::now_ms())
}

#[test]
fn only_your_own_messages_start_the_wait() {
    let mut cache = cache(Permissions::SEND_MESSAGES);
    say(&mut cache, 100, "2");
    assert_eq!(left(&cache), None);
    say(&mut cache, 101, "1");
    assert!((29_000..=30_000).contains(&left(&cache).unwrap()));
}

#[test]
fn hearing_about_the_same_message_twice_waits_once() {
    let mut cache = cache(Permissions::SEND_MESSAGES);
    say(&mut cache, 101, "1");
    cache.cooldowns.insert(CHANNEL, (MessageId::new(101), 0));
    say(&mut cache, 101, "1");
    assert_eq!(left(&cache), None);
}

#[test]
fn people_who_skip_slow_mode_never_wait() {
    let mut cache = cache(Permissions::BYPASS_SLOWMODE);
    say(&mut cache, 101, "1");
    cache.hold_sending(CHANNEL, Duration::from_secs(9));
    assert_eq!(left(&cache), None);
}

#[test]
fn a_refusal_sets_the_wait_discord_gave() {
    let mut cache = cache(Permissions::SEND_MESSAGES);
    cache.hold_sending(CHANNEL, Duration::from_secs(9));
    assert!((8_000..=9_000).contains(&left(&cache).unwrap()));
}
