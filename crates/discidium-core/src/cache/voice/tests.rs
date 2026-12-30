use serde_json::json;

use super::super::tests::{event, user};
use super::*;

#[test]
fn stream_boost_tracks_guild_properties_and_partial_updates() {
    let mut cache = Cache::default();
    let voice = ChannelId::new(112);
    cache.apply(&event(
        "READY",
        &json!({
            "session_id": "s",
            "user": user("1", "me"),
            "guilds": [{
                "id": "100",
                "properties": {"premium_tier": 2},
                "channels": [{"id": voice, "type": 2}]
            }],
            "private_channels": [{"id": "200", "type": 1}, {"id": "201", "type": 3}]
        }),
    ));
    assert_eq!(cache.stream_boost(voice), 2);
    assert_eq!(cache.stream_boost(ChannelId::new(200)), 0);
    assert_eq!(cache.stream_boost(ChannelId::new(201)), 0);
    assert_eq!(cache.stream_boost(ChannelId::new(999)), 0);

    for (update, expected) in [
        (json!({"id": "100", "premium_tier": 3}), 3),
        (json!({"id": "100", "name": "Renamed"}), 3),
        (json!({"id": "100", "premium_tier": 0}), 0),
    ] {
        cache.apply(&event("GUILD_UPDATE", &update));
        assert_eq!(cache.stream_boost(voice), expected);
    }
}
