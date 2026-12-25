use serde_json::{Value, json};

use super::*;

const GUILD: GuildId = GuildId::new(1);
const ME: UserId = UserId::new(10);
const HELPER: UserId = UserId::new(11);
const PEER: UserId = UserId::new(12);
const BOSS: UserId = UserId::new(13);
const OWNER: UserId = UserId::new(14);
const STRANGER: UserId = UserId::new(15);

fn event(name: &str, data: &Value) -> Event {
    let raw = RawValue::from_string(data.to_string()).unwrap();
    Event::parse(name, &raw).unwrap()
}

fn member(user: UserId, roles: &[&str]) -> Value {
    json!({ "user": { "id": user, "username": format!("user{user}") }, "roles": roles })
}

fn cache(my_permissions: Permissions) -> Cache {
    let mut cache = Cache::default();
    cache.apply(&event(
        "READY",
        &json!({
            "session_id": "s",
            "user": { "id": ME, "username": "me" },
            "guilds": [{
                "id": GUILD,
                "name": "Test",
                "owner_id": OWNER,
                "roles": [
                    { "id": "1", "name": "@everyone", "position": 0, "permissions": "3214336" },
                    { "id": "2", "name": "helper", "position": 1, "permissions": "0" },
                    { "id": "3", "name": "mod", "position": 2, "permissions": my_permissions },
                    { "id": "4", "name": "twin", "position": 2, "permissions": "0" },
                    { "id": "5", "name": "boss", "position": 3, "permissions": "8" },
                    { "id": "6", "name": "app", "position": 1, "permissions": "0", "managed": true },
                ],
                "channels": [
                    { "id": "100", "type": 0, "name": "general", "position": 0 },
                    { "id": "101", "type": 2, "name": "Lounge", "position": 0 },
                    { "id": "102", "type": 2, "name": "Studio", "position": 1 },
                    { "id": "103", "type": 2, "name": "Office", "position": 2,
                      "permission_overwrites": [{ "id": "1", "type": 0, "allow": "0", "deny": "1048576" }] },
                ],
                "voice_states": [{ "user_id": BOSS, "channel_id": "101" }],
                "members": [
                    member(ME, &["3"]),
                    member(HELPER, &["2"]),
                    member(PEER, &["3", "4"]),
                    member(BOSS, &["5"]),
                    member(OWNER, &[]),
                ],
            }],
        }),
    ));
    cache
}

const ALL_MODERATION: Permissions = Permissions(
    Permissions::KICK_MEMBERS.0
        | Permissions::BAN_MEMBERS.0
        | Permissions::MODERATE_MEMBERS.0
        | Permissions::MANAGE_NICKNAMES.0
        | Permissions::MANAGE_ROLES.0,
);

#[test]
fn moderators_only_reach_people_below_them() {
    let cache = cache(ALL_MODERATION);
    let helper = cache.member_powers(GUILD, HELPER);
    assert!(helper.kick && helper.ban && helper.time_out && helper.nickname);
    for higher in [PEER, BOSS, OWNER, ME] {
        let powers = cache.member_powers(GUILD, higher);
        assert!(!powers.kick && !powers.ban && !powers.time_out, "{higher}");
    }
}

#[test]
fn the_older_of_two_roles_at_one_height_is_higher() {
    let mut cache = cache(ALL_MODERATION);
    cache.role_changed(GUILD, PEER, RoleId::new(3), false);
    assert!(cache.outranks(GUILD, PEER));
}

#[test]
fn someone_who_left_can_be_banned_but_not_kicked() {
    let cache = cache(ALL_MODERATION);
    let powers = cache.member_powers(GUILD, STRANGER);
    assert!(powers.ban);
    assert!(!powers.kick && !powers.time_out && !powers.nickname && !powers.roles);
}

#[test]
fn people_without_permissions_get_no_powers() {
    let cache = cache(Permissions::NONE);
    assert!(!cache.member_powers(GUILD, HELPER).any());
    assert!(!cache.server_powers(GUILD).settings());
}

#[test]
fn powers_stay_hidden_until_your_own_roles_are_known() {
    let mut cache = cache(ALL_MODERATION);
    cache.guilds.get_mut(&GUILD).unwrap().my_roles = None;
    cache.guild_members.remove(&(GUILD, ME));
    assert!(!cache.member_powers(GUILD, HELPER).any());
}

#[test]
fn only_plain_roles_below_yours_can_be_given() {
    let cache = cache(ALL_MODERATION);
    let names: Vec<&str> = cache
        .assignable_roles(GUILD)
        .into_iter()
        .map(|role| role.name.as_str())
        .collect();
    assert_eq!(names, ["twin", "helper"]);
}

#[test]
fn voice_powers_ignore_role_order_and_need_someone_in_voice() {
    let voice = Permissions(Permissions::MUTE_MEMBERS.0 | Permissions::MOVE_MEMBERS.0);
    let cache = cache(voice);
    let boss = cache.member_powers(GUILD, BOSS);
    assert!(boss.mute && boss.relocate && !boss.deafen);
    assert!(!cache.member_powers(GUILD, HELPER).mute);
    let places: Vec<u64> = cache
        .voice_destinations(GUILD, BOSS)
        .into_iter()
        .map(|channel| channel.id.get())
        .collect();
    assert_eq!(places, [102]);
}

#[test]
fn a_time_out_takes_your_permissions_until_it_ends() {
    let mut cache = cache(ALL_MODERATION);
    let time_out = |until: &str| {
        event(
            "GUILD_MEMBER_UPDATE",
            &json!({
                "guild_id": GUILD,
                "user": { "id": ME, "username": "me" },
                "roles": ["3"],
                "communication_disabled_until": until,
            }),
        )
    };
    let general = cache.channel(ChannelId::new(100)).unwrap().clone();
    assert!(cache.can_send(&general));
    cache.apply(&time_out("2999-01-01T00:00:00+00:00"));
    assert!(cache.timed_out_until(GUILD, ME).is_some());
    assert!(cache.can_view(&general) && !cache.can_send(&general));
    assert!(!cache.member_powers(GUILD, HELPER).any());
    cache.apply(&time_out("2020-01-01T00:00:00+00:00"));
    assert!(cache.can_send(&general));
}

#[test]
fn an_invite_goes_to_the_open_channel_when_it_allows_one() {
    let cache = cache(Permissions::CREATE_INVITE);
    let channel = |id| Some(ChannelId::new(id));
    assert_eq!(cache.invite_channel(GUILD, channel(102)), channel(102));
    assert_eq!(cache.invite_channel(GUILD, channel(999)), channel(100));
    let nobody = self::cache(Permissions::NONE);
    assert_eq!(nobody.invite_channel(GUILD, channel(100)), None);
}
