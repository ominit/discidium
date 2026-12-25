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
    let moved = cache().step_role(GUILD, RoleId::new(2), Step::Up);
    assert_eq!(moved, [(RoleId::new(3), 1), (RoleId::new(2), 2)]);
}

#[test]
fn roles_never_pass_your_own_or_everyone() {
    let cache = cache();
    for (role, step) in [
        (3, Step::Up),
        (4, Step::Down),
        (5, Step::Down),
        (2, Step::Down),
        (1, Step::Up),
    ] {
        assert!(
            cache.step_role(GUILD, RoleId::new(role), step).is_empty(),
            "{role}"
        );
    }
}
