use serde_json::json;

use super::*;
use crate::cache::tests::{event, ready_cache, user};

#[test]
fn supplemental_presences_keep_guild_positions_and_independent_device_statuses() {
    let mut cache = Cache::default();
    cache.apply(&event(
        "READY",
        &json!({
            "user": user("1", "me"), "session_id": "s",
            "guilds": [{"id": "100", "unavailable": true}, {"id": "200", "name": "Guild"}],
            "users": [user("2", "friend"), user("3", "member")],
        }),
    ));
    cache.apply(&event(
        "READY_SUPPLEMENTAL",
        &json!({
            "guilds": [{"id": "100"}, {"id": "200"}],
            "merged_presences": {
                "guilds": [[], [
                    {"user_id": "bad", "status": "idle"},
                    {"user_id": "3", "status": "dnd",
                     "client_status": {"desktop": "dnd", "mobile": "idle", "web": "online"}},
                ]],
                "friends": [
                    {"user_id": "bad", "status": "idle"},
                    {"user": {"id": "2"}, "status": "online", "client_status": {"web": "online"}}
                ],
            },
        }),
    ));
    let member = cache.presence(UserId::new(3)).unwrap();
    assert_eq!(member.guild_id, Some(GuildId::new(200)));
    assert_eq!(member.status, Status::Dnd);
    assert_eq!(member.client_status.desktop, Some(Status::Dnd));
    assert_eq!(member.client_status.mobile, Some(Status::Idle));
    assert_eq!(member.client_status.web, Some(Status::Online));
    let friend = cache.presence(UserId::new(2)).unwrap();
    assert_eq!(friend.client_status.web, Some(Status::Online));
}

#[test]
fn partial_member_and_gateway_updates_keep_devices_until_the_next_device_snapshot() {
    let mut cache = Cache::default();
    cache.apply(&event(
        "READY",
        &json!({
            "user": user("1", "me"), "session_id": "s",
            "guilds": [{"id": "100", "name": "Guild"}],
            "merged_presences": {"friends": [{
                "user_id": "2", "status": "online",
                "client_status": {"desktop": "online", "mobile": "idle"},
                "activities": [{"type": 0, "name": "Celeste"}],
            }]},
        }),
    ));
    cache.apply(&event(
        "GUILD_MEMBER_LIST_UPDATE",
        &json!({
            "guild_id": "100", "id": "everyone",
            "ops": [{"op": "SYNC", "range": [0, 99], "items": [
                {"group": {"id": "online", "count": 1}},
                {"member": {"user": user("2", "friend"), "presence": {"status": "idle"}}}
            ]}],
        }),
    ));
    cache.apply(&event(
        "PRESENCE_UPDATE",
        &json!({"user": {"id": "2"}, "guild_id": "100", "status": "dnd"}),
    ));
    let id = UserId::new(2);
    let friend = cache.presence(id).unwrap();
    assert_eq!(friend.status, Status::Dnd);
    assert_eq!(friend.client_status.desktop, Some(Status::Online));
    assert_eq!(friend.client_status.mobile, Some(Status::Idle));
    assert_eq!(friend.activities.len(), 1);

    cache.apply(&event(
        "GUILD_MEMBER_LIST_UPDATE",
        &json!({
            "guild_id": "100", "id": "everyone",
            "ops": [{"op": "UPDATE", "index": 1, "item": {"member": {
                "user": user("2", "friend"), "presence": {"client_status": {"web": "idle"}}
            }}}],
        }),
    ));
    let friend = cache.presence(id).unwrap();
    assert_eq!(friend.status, Status::Dnd);
    assert_eq!(friend.client_status.desktop, None);
    assert_eq!(friend.client_status.mobile, None);
    assert_eq!(friend.client_status.web, Some(Status::Idle));

    cache.apply(&event(
        "PRESENCE_UPDATE",
        &json!({"user": {"id": "2"}, "status": "online", "client_status": {}, "activities": []}),
    ));
    let friend = cache.presence(id).unwrap();
    assert_eq!(friend.client_status, ClientStatus::default());
    assert!(friend.activities.is_empty());
}

#[test]
fn a_partial_chunk_keeps_devices_but_going_offline_clears_them() {
    let mut cache = ready_cache();
    let id = UserId::new(3);
    for status in ["invisible", "offline"] {
        cache.apply(&event(
            "PRESENCE_UPDATE",
            &json!({"user": {"id": "3"}, "status": "idle", "client_status": {"web": "idle"}}),
        ));
        cache.apply(&event(
            "GUILD_MEMBERS_CHUNK",
            &json!({
                "guild_id": "100", "chunk_index": 0, "chunk_count": 1,
                "members": [{"user": user("3", "member")}],
                "presences": [{"user": {"id": "3"}, "status": "online",
                               "activities": [{"type": 0, "name": "Celeste"}]}],
            }),
        ));
        let presence = cache.presence(id).unwrap();
        assert_eq!(presence.client_status.web, Some(Status::Idle));
        assert_eq!(presence.status, Status::Online);
        assert_eq!(presence.activities.len(), 1);
        cache.apply(&event(
            "PRESENCE_UPDATE",
            &json!({"user": {"id": "3"}, "status": status}),
        ));
        let presence = cache.presence(id).unwrap();
        assert_eq!(presence.client_status, ClientStatus::default());
        assert!(presence.activities.is_empty());
    }
}
