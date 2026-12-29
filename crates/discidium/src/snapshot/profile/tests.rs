use discidium_replay::{Entry, Recording};
use rune::HourCycle;
use serde_json::json;

use super::*;
use crate::demo;

const ADA: UserId = UserId::new(1001);
const GRACE: UserId = UserId::new(1002);
const HELPER: UserId = UserId::new(1004);
const ME: UserId = UserId::new(1000);
const GUILD: GuildId = GuildId::new(2000);

fn load(cache: &mut Cache, user: UserId, profile: serde_json::Value) {
    let asked = Instant::now();
    cache.start_profile(user, Some(GUILD), asked);
    let profile = serde_json::from_value(profile).unwrap();
    cache.set_profile(user, Some(GUILD), profile, asked);
}

fn shown(cache: &Cache, user: UserId) -> ProfileView {
    profile_view(cache, Some(GUILD), user, &Today::now(HourCycle::H24)).unwrap()
}

fn as_bot() -> Cache {
    let mut recording = Recording::demo();
    for entry in &mut recording.entries {
        if let Entry::GatewayReceived { payload } = entry
            && let Some(me) = payload.pointer_mut("/d/user")
        {
            me["bot"] = json!(true);
        }
    }
    demo::cache(&recording)
}

#[test]
fn a_loaded_profile_fills_every_part() {
    let mut cache = demo::cache(&Recording::demo());
    load(
        &mut cache,
        ADA,
        json!({
            "user": {"id": "1001", "accent_color": 7},
            "user_profile": {"bio": "hi", "pronouns": "she/her", "banner": "b", "theme_colors": [1, 2]},
            "badges": [{"id": "x", "description": "Early Supporter", "icon": "early"}],
            "mutual_guilds": [{"id": "2000", "nick": "Ada L"}, {"id": "99"}],
            "mutual_friends": [{"id": "1002", "username": "grace", "global_name": "Grace"}],
        }),
    );
    let ada = shown(&cache, ADA);
    assert_eq!((ada.accent, ada.theme), (Some(7), Some([1, 2])));
    assert!(ada.banner.unwrap().contains("/banners/1001/b.png"));
    assert_eq!(ada.playing[0].name, "Block Game");
    assert_eq!(ada.badges[0].label, "Early Supporter");
    let icon = ada.badges[0].icon.as_deref().unwrap();
    assert!(icon.contains("/badge-icons/early"));
    assert_eq!(
        ada.mutual_servers.len(),
        1,
        "a server you left is not listed"
    );
    assert_eq!(ada.mutual_servers[0].nickname.as_deref(), Some("Ada L"));
    assert_eq!(ada.mutual_friends[0].status, Status::Idle);
    assert!(ada.can_block && ada.can_message && ada.every_server_known);
}

#[test]
fn a_custom_status_is_kept_apart_from_activities() {
    let grace = shown(&demo::cache(&Recording::demo()), GRACE);
    assert_eq!(grace.custom_status.as_deref(), Some("tea first"));
    assert_eq!(grace.playing.len(), 1);
    assert_eq!(grace.playing[0].doing, Doing::Listening);
}

#[test]
fn your_own_profile_has_nothing_to_send_block_or_share() {
    let mut cache = demo::cache(&Recording::demo());
    load(&mut cache, ME, json!({"mutual_guilds": [{"id": "2000"}]}));
    let me = shown(&cache, ME);
    assert!(me.own && !me.can_block && !me.can_message);
    assert!(me.mutual_servers.is_empty());
}

#[test]
fn a_bot_sees_only_what_bots_can_know() {
    let cache = as_bot();
    let ada = shown(&cache, ADA);
    assert!(!ada.can_block);
    assert!(ada.can_message);
    assert!(ada.mutual_friends.is_empty() && ada.badges.is_empty());
    let servers: Vec<&str> = ada
        .mutual_servers
        .iter()
        .map(|server| server.name.as_str())
        .collect();
    assert_eq!(servers, ["Rust Corner"], "from the members it has seen");
    assert!(!ada.every_server_known);
    let helper = shown(&cache, HELPER);
    assert!(!helper.can_message, "bots can't message bots");
}
