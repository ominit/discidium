use discidium_core::model::gateway::Event;
use serde_json::json;

use super::*;

fn rows(group: &str, index: usize, id: &str, nick: &str) -> MemberRows {
    let mut cache = Cache::default();
    let update = json!({
        "guild_id": "100",
        "groups": [{"id": group, "count": 3}],
        "ops": [
            {"op": "UPDATE", "index": 0, "item": {"group": {"id": group}}},
            {"op": "UPDATE", "index": index, "item": {"member": {
                "user": {"id": id, "username": "alex"}, "nick": nick
            }}}
        ]
    });
    let update = serde_json::from_value(update).unwrap();
    cache.apply(&Event::MemberListUpdate(update));
    let guild = GuildId::new(100);
    member_rows(&cache, guild, cache.member_rows(guild))
}

#[test]
fn version_tracks_sparse_row_keys_but_not_display_names() {
    let original = rows("online", 2, "7", "Alex");
    let renamed = rows("online", 2, "7", "Lex");
    assert_ne!(original.get(2), renamed.get(2));
    assert_eq!(original.version(), renamed.version());
    for changed in [
        rows("online", 3, "7", "Alex"),
        rows("online", 2, "8", "Alex"),
        rows("offline", 2, "7", "Alex"),
    ] {
        assert_eq!(original.count(), changed.count());
        assert_ne!(original.version(), changed.version());
    }
}
