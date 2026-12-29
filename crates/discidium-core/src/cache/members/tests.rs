use serde_json::{Value, json};

use super::*;
use crate::cache::tests::{event, ready_cache, user};

const GUILD: GuildId = GuildId::new(100);

fn group(id: &str) -> Value {
    json!({"group": {"id": id}})
}

fn member(id: &str, status: &str, activities: &Value) -> Value {
    let client_status = if status == "offline" {
        json!({})
    } else {
        json!({"desktop": status})
    };
    json!({"member": {
        "user": user(id, &format!("user{id}")),
        "roles": [],
        "nick": null,
        "communication_disabled_until": null,
        "presence": {
            "user": {"id": id},
            "status": status,
            "client_status": client_status,
            "activities": activities,
        },
    }})
}

fn update(cache: &mut Cache, online: u32, offline: u32, ops: &Value) {
    let mut groups = Vec::new();
    for (id, count) in [("online", online), ("offline", offline)] {
        if count > 0 {
            groups.push(json!({"id": id, "count": count}));
        }
    }
    cache.apply(&event(
        "GUILD_MEMBER_LIST_UPDATE",
        &json!({
            "guild_id": "100", "id": "everyone",
            "online_count": online, "member_count": online + offline,
            "groups": groups, "ops": ops,
        }),
    ));
}

fn synced() -> Cache {
    let mut cache = ready_cache();
    update(
        &mut cache,
        2,
        2,
        &json!([{"op": "SYNC", "range": [0, 99], "items": [
            group("online"),
            member("1", "dnd", &json!([
                {"type": 4, "id": "custom", "name": "Custom Status",
                 "emoji": {"name": "leaf", "id": "77", "animated": false}},
                {"type": 0, "id": "a1", "name": "Celeste"},
            ])),
            member("2", "online", &json!([])),
            group("offline"),
            member("3", "offline", &json!([])),
            member("4", "offline", &json!([])),
        ]}]),
    );
    cache
}

fn rows(cache: &Cache) -> Vec<String> {
    cache
        .member_rows(GUILD)
        .iter()
        .map(|row| match row {
            None => "?".to_owned(),
            Some(ListItem::Group(group)) => format!("{} {}", group.id, group.count),
            Some(ListItem::Member(member)) => member.user.username.clone(),
        })
        .collect()
}

fn games(cache: &Cache, id: u64) -> Vec<&str> {
    cache
        .presence(UserId::new(id))
        .unwrap()
        .activities
        .iter()
        .filter_map(|activity| activity["name"].as_str())
        .collect()
}

#[test]
fn shorter_sync_replaces_the_whole_range_without_shifting_other_pages() {
    let mut cache = synced();
    cache.apply(&event(
        "GUILD_MEMBER_LIST_UPDATE",
        &json!({
            "guild_id":"100", "id":"everyone",
            "ops":[{"op":"SYNC","range":[1,2],"items":[member("2", "online", &json!([]))]}]
        }),
    ));
    assert_eq!(
        rows(&cache),
        ["online 2", "user2", "?", "offline 2", "user3", "user4"]
    );
    cache.apply(&event(
        "GUILD_MEMBER_LIST_UPDATE",
        &json!({
            "guild_id":"100", "id":"everyone",
            "ops":[{"op":"SYNC","range":[3,99],"items":[]}]
        }),
    ));
    assert_eq!(rows(&cache), ["online 2", "user2", "?", "?", "?", "?"]);
}

#[test]
fn group_rows_take_their_counts_from_the_group_list() {
    let mut cache = synced();
    assert_eq!(
        rows(&cache),
        ["online 2", "user1", "user2", "offline 2", "user3", "user4"]
    );

    update(
        &mut cache,
        3,
        1,
        &json!([
            {"op": "DELETE", "index": 4},
            {"op": "INSERT", "index": 3, "item": member("3", "online", &json!([]))},
        ]),
    );
    assert_eq!(
        rows(&cache),
        ["online 3", "user1", "user2", "user3", "offline 1", "user4"]
    );
    assert_eq!(
        cache.member_counts(GUILD),
        Some(MemberCounts {
            online: 3,
            total: 4
        })
    );
}

#[test]
fn counts_change_even_when_no_loaded_row_does() {
    let mut cache = synced();
    update(&mut cache, 2, 5, &json!([]));
    assert_eq!(
        rows(&cache),
        [
            "online 2",
            "user1",
            "user2",
            "offline 5",
            "user3",
            "user4",
            "?",
            "?",
            "?"
        ]
    );
}

#[test]
fn listed_people_bring_their_activities_and_devices() {
    let mut cache = synced();
    assert_eq!(games(&cache, 1), ["Custom Status", "Celeste"]);
    assert_eq!(
        cache
            .presence(UserId::new(1))
            .unwrap()
            .client_status
            .desktop,
        Some(Status::Dnd)
    );

    update(
        &mut cache,
        2,
        2,
        &json!([
            {"op": "UPDATE", "index": 1, "item": member("1", "idle", &json!([]))},
            {"op": "UPDATE", "index": 2, "item": member(
                "2", "online", &json!([{"type": 0, "id": "b2", "name": "Balatro"}]))},
        ]),
    );
    assert!(games(&cache, 1).is_empty());
    assert_eq!(cache.presence(UserId::new(1)).unwrap().status, Status::Idle);
    assert_eq!(games(&cache, 2), ["Balatro"]);
}

#[test]
fn a_partial_presence_preserves_the_game_until_it_is_cleared() {
    let mut cache = synced();
    let change = |cache: &mut Cache, presence: Value| {
        update(
            cache,
            2,
            2,
            &json!([{
                "op": "UPDATE", "index": 1,
                "item": {"member": {"user":user("1", "user1"), "presence":presence}}
            }]),
        );
    };
    change(&mut cache, json!({"status":"idle"}));
    assert_eq!(games(&cache, 1), ["Custom Status", "Celeste"]);
    let updated = cache.presence(UserId::new(1)).unwrap();
    assert_eq!(updated.status, Status::Idle);
    assert_eq!(updated.client_status.desktop, Some(Status::Dnd));
    change(&mut cache, json!({"status":"offline"}));
    assert!(games(&cache, 1).is_empty());
    assert_eq!(
        cache.presence(UserId::new(1)).unwrap().client_status,
        ClientStatus::default()
    );
}
