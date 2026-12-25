use serde_json::{Value, json};

use super::*;

const GUILD: GuildId = GuildId::new(1);

fn apply(cache: &mut Cache, name: &str, data: &Value) {
    let raw = RawValue::from_string(data.to_string()).unwrap();
    cache.apply(&Event::parse(name, &raw).unwrap());
}

fn invite(code: &str, created: &str) -> Invite {
    serde_json::from_value(json!({
        "code": code, "guild": { "id": "1" }, "channel": { "id": "2" }, "created_at": created,
    }))
    .unwrap()
}

fn codes(cache: &Cache) -> Vec<&str> {
    match cache.invites(GUILD) {
        Some(Listing::Ready(invites)) => {
            invites.iter().map(|invite| invite.code.as_str()).collect()
        }
        _ => Vec::new(),
    }
}

#[test]
fn invites_follow_the_gateway_once_loaded() {
    let mut cache = Cache::default();
    let created = json!({
        "code": "new", "guild_id": "1", "channel_id": "2", "created_at": "2026-03-01T00:00:00Z",
    });
    apply(&mut cache, "INVITE_CREATE", &created);
    assert_eq!(cache.invites(GUILD), None);
    cache.set_invites(
        GUILD,
        Listing::Ready(vec![
            invite("old", "2026-01-01T00:00:00Z"),
            invite("mid", "2026-02-01T00:00:00Z"),
        ]),
    );
    apply(&mut cache, "INVITE_CREATE", &created);
    assert_eq!(codes(&cache), ["new", "mid", "old"]);
    apply(
        &mut cache,
        "INVITE_DELETE",
        &json!({ "code": "mid", "guild_id": "1", "channel_id": "2" }),
    );
    assert_eq!(codes(&cache), ["new", "old"]);
}

#[test]
fn bans_follow_the_gateway_and_keep_the_reason_we_gave() {
    let mut cache = Cache::default();
    let ada = json!({ "guild_id": "1", "user": { "id": "5", "username": "ada" } });
    cache.add_bans(GUILD, Vec::new(), false);
    apply(&mut cache, "GUILD_BAN_ADD", &ada);
    cache.explain_ban(GUILD, UserId::new(5), Some("spam".to_owned()));
    apply(&mut cache, "GUILD_BAN_ADD", &ada);
    let reason = |cache: &Cache| match cache.bans(GUILD) {
        Some(Listing::Ready(bans)) => bans
            .people
            .get(&UserId::new(5))
            .map(|ban| ban.reason.clone()),
        _ => None,
    };
    assert_eq!(reason(&cache), Some(Some("spam".to_owned())));
    apply(&mut cache, "GUILD_BAN_REMOVE", &ada);
    assert_eq!(reason(&cache), None);
}

#[test]
fn a_new_page_of_bans_adds_to_the_first() {
    let mut cache = Cache::default();
    let ban = |id: u64| {
        serde_json::from_value::<Ban>(json!({ "user": { "id": id, "username": "x" } })).unwrap()
    };
    cache.add_bans(GUILD, vec![ban(1), ban(2)], true);
    cache.add_bans(GUILD, vec![ban(3)], false);
    let Some(Listing::Ready(bans)) = cache.bans(GUILD) else {
        panic!("bans are not loaded");
    };
    assert_eq!(bans.people.len(), 3);
    assert!(!bans.more);
}
