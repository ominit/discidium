use serde_json::json;

use super::*;

const GUILD: GuildId = GuildId::new(1);

fn cache() -> Cache {
    let mut cache = Cache::default();
    let ready = json!({
        "session_id": "s",
        "user": { "id": "10", "username": "me" },
        "guilds": [{
            "id": "1", "owner_id": "99",
            "roles": [
                { "id": "1", "name": "@everyone", "position": 0 },
                { "id": "2", "name": "low", "position": 1 },
                { "id": "3", "name": "mid", "position": 2 },
                { "id": "4", "name": "mine", "position": 3, "permissions": "268435456" },
                { "id": "5", "name": "top", "position": 4 },
            ],
            "members": [{ "user": { "id": "10", "username": "me" }, "roles": ["4"] }],
        }],
    });
    let raw = RawValue::from_string(ready.to_string()).unwrap();
    cache.apply(&Event::parse("READY", &raw).unwrap());
    cache
}

#[test]
fn everyone_is_always_last() {
    let mut cache = cache();
    if let Some(info) = cache.guilds.get_mut(&GUILD) {
        info.roles.swap(0, 3);
    }
    let names: Vec<&str> = cache
        .roles(GUILD)
        .iter()
        .map(|role| role.name.as_str())
        .collect();
    assert_eq!(names, ["top", "mine", "mid", "low", "@everyone"]);
}

#[test]
fn a_step_sends_only_the_two_that_swap() {
    let moved = cache().role_positions(GUILD, RoleId::new(2), RoleMove::Up);
    assert_eq!(moved, [(RoleId::new(3), 1), (RoleId::new(2), 2)]);
}

#[test]
fn roles_never_pass_your_own_or_everyone() {
    let cache = cache();
    for (role, step) in [
        (3, RoleMove::Up),
        (4, RoleMove::Down),
        (5, RoleMove::Down),
        (2, RoleMove::Down),
        (1, RoleMove::Up),
    ] {
        assert!(
            cache
                .role_positions(GUILD, RoleId::new(role), step)
                .is_empty(),
            "{role}"
        );
    }
}

fn role(cache: &mut Cache, id: u64) -> &mut Role {
    cache
        .guilds
        .get_mut(&GUILD)
        .unwrap()
        .roles
        .iter_mut()
        .find(|role| role.id == RoleId::new(id))
        .unwrap()
}

fn drag(cache: &Cache, source: u64, target: u64) -> Vec<(u64, i32)> {
    cache
        .role_positions(
            GUILD,
            RoleId::new(source),
            RoleMove::Onto(RoleId::new(target)),
        )
        .into_iter()
        .map(|(id, position)| (id.get(), position))
        .collect()
}

#[test]
fn a_drag_rotates_only_the_affected_roles_in_either_direction() {
    let mut cache = cache();
    cache.guilds.get_mut(&GUILD).unwrap().owner_id = Some(UserId::new(10));
    role(&mut cache, 5).position = 8;
    assert_eq!(drag(&cache, 2, 4), [(3, 1), (4, 2), (2, 3)]);
    assert_eq!(drag(&cache, 4, 2), [(4, 1), (2, 2), (3, 3)]);
    assert_eq!(drag(&cache, 2, 3), [(3, 1), (2, 2)]);
}

#[test]
fn a_drag_requires_both_roles_and_current_permission() {
    let mut cache = cache();
    for (from, to) in [(1, 2), (2, 1), (2, 2), (2, 4), (5, 2), (2, 99), (99, 2)] {
        assert!(drag(&cache, from, to).is_empty(), "{from} to {to}");
    }
    role(&mut cache, 4).permissions = Permissions::NONE;
    assert!(drag(&cache, 3, 2).is_empty());
}

#[test]
fn managed_roles_are_not_repositioned_by_a_drag_or_a_step() {
    let mut cache = cache();
    cache.guilds.get_mut(&GUILD).unwrap().owner_id = Some(UserId::new(10));
    role(&mut cache, 3).managed = true;
    for (from, to) in [(2, 3), (3, 2), (4, 2), (2, 5)] {
        assert!(drag(&cache, from, to).is_empty(), "{from} to {to}");
    }
    assert!(
        cache
            .role_positions(GUILD, RoleId::new(2), RoleMove::Up)
            .is_empty()
    );
    assert_eq!(drag(&cache, 5, 4), [(5, 3), (4, 4)]);
}

#[test]
fn tied_positions_do_not_push_a_role_past_your_own() {
    let mut cache = cache();
    role(&mut cache, 3).position = 1;
    assert_eq!(drag(&cache, 3, 2), [(3, 2)]);
    role(&mut cache, 4).position = 2;
    assert!(drag(&cache, 3, 2).is_empty());
}
