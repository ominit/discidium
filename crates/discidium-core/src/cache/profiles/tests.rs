use serde_json::{Value, json};

use super::super::tests::{event, ready, user};
use super::*;

const ADA: UserId = UserId::new(2);
const ME: UserId = UserId::new(1);
const FIRST: Option<GuildId> = Some(GuildId::new(100));
const SECOND: Option<GuildId> = Some(GuildId::new(200));

fn page(bio: &str, here: &str) -> Profile {
    let page = json!({
        "user_profile": {"bio": bio, "pronouns": "she/her", "banner": "wide"},
        "guild_member_profile": {"bio": here, "banner": "here"},
        "guild_member": {"avatar": "face"},
        "badges": [{"description": "Early Supporter"}],
        "mutual_guilds": [{"id": "100", "nick": "Ada L"}, {"id": "200"}],
        "mutual_friends": [user("3", "other")],
        "connected_accounts": [{"type": "github", "name": "ada"}],
    });
    serde_json::from_value(page).unwrap()
}

fn text(bio: &str) -> ProfileText {
    ProfileText {
        bio: Some(bio.to_owned()),
        ..ProfileText::default()
    }
}

fn known() -> (Cache, Instant) {
    let (mut cache, now) = (Cache::default(), Instant::now());
    cache.apply(&ready());
    assert!(cache.start_profile(ADA, FIRST, now));
    cache.set_profile(ADA, FIRST, page("everywhere", "only here"), now);
    (cache, now)
}

fn bio(cache: &Cache, guild: Option<GuildId>) -> Option<&str> {
    cache.profile(ADA, guild)?.bio()
}

fn happens(cache: &mut Cache, name: &str, data: &Value) {
    cache.apply(&event(name, data));
}

#[test]
fn another_server_starts_with_everything_but_the_server_profile() {
    let (mut cache, now) = known();
    for place in [SECOND, None] {
        assert!(cache.start_profile(ADA, place, now), "it is still asked");
        let shown = cache.profile(ADA, place).unwrap();
        assert_eq!(shown.bio(), Some("everywhere"));
        assert_eq!(shown.guild_member_profile, None);
        assert_eq!(shown.guild_member, None);
        let banner = shown.banner_url(ADA, place, 512).unwrap();
        assert!(banner.contains("/banners/2/wide.png"), "{banner}");
        assert_eq!(shown.badges.len(), 1);
        assert_eq!(shown.mutual_friends.len(), 1);
    }
    assert_eq!(bio(&cache, FIRST), Some("only here"));
    assert_eq!(cache.profile(UserId::new(3), SECOND), None);
}

#[test]
fn reopening_asks_again_only_once_it_is_old() {
    let (mut cache, now) = known();
    assert!(!cache.start_profile(ADA, FIRST, now + FRESH_FOR / 2));
    assert!(cache.start_profile(ADA, FIRST, now + FRESH_FOR));
    assert_eq!(bio(&cache, FIRST), Some("only here"));
}

#[test]
fn a_fresh_answer_updates_every_server_and_keeps_their_own_parts() {
    let (mut cache, now) = known();
    let later = now + Duration::from_secs(1);
    cache.start_profile(ADA, SECOND, later);
    let mut fresh = page("rewritten", "");
    fresh.badges.clear();
    cache.set_profile(ADA, SECOND, fresh, later);
    let first = cache.profile(ADA, FIRST).unwrap();
    assert_eq!(first.bio(), Some("only here"));
    assert_eq!(
        first.user_profile.as_ref().unwrap().bio.as_deref(),
        Some("rewritten")
    );
    assert!(first.badges.is_empty());
    assert_eq!(bio(&cache, SECOND), Some("rewritten"));
}

#[test]
fn a_late_answer_does_not_bring_old_parts_back() {
    let (mut cache, now) = (Cache::default(), Instant::now());
    let later = now + Duration::from_secs(1);
    cache.start_profile(ADA, FIRST, now);
    cache.start_profile(ADA, SECOND, later);
    cache.set_profile(ADA, SECOND, page("new", ""), later);
    assert_eq!(bio(&cache, FIRST), Some("new"), "a waiting card fills in");
    cache.set_profile(ADA, FIRST, page("old", "only here"), now);
    assert_eq!(bio(&cache, SECOND), Some("new"));
    let first = cache.profile(ADA, FIRST).unwrap();
    assert_eq!(first.bio(), Some("only here"));
    assert_eq!(
        first.user_profile.as_ref().unwrap().bio.as_deref(),
        Some("new")
    );
}

#[test]
fn a_failure_keeps_what_is_known_and_a_refusal_forgets_it() {
    let (mut cache, now) = known();
    cache.start_profile(ADA, SECOND, now);
    cache.profile_failed(ADA, SECOND, now);
    assert_eq!(bio(&cache, SECOND), Some("everywhere"));
    assert!(
        cache.start_profile(ADA, SECOND, now),
        "reopening tries again"
    );
    cache.profile_denied(ADA, SECOND, now);
    assert_eq!(cache.profile(ADA, FIRST), None);
    assert_eq!(cache.profile(ADA, SECOND), None);
    assert!(!cache.start_profile(ADA, SECOND, now));
    assert!(cache.start_profile(ADA, FIRST, now));
}

#[test]
fn someone_leaving_a_server_takes_their_server_profile_along() {
    let (mut cache, now) = known();
    let left = json!({"guild_id": "100", "user": user("2", "ada")});
    happens(&mut cache, "GUILD_MEMBER_REMOVE", &left);
    let shown = cache.profile(ADA, FIRST).unwrap();
    assert_eq!(shown.bio(), Some("everywhere"));
    assert_eq!(shown.guild_member, None);
    let shared: Vec<GuildId> = shown.mutual_guilds.iter().map(|mutual| mutual.id).collect();
    assert_eq!(shared, [GuildId::new(200)]);
    assert!(cache.start_profile(ADA, FIRST, now));
}

#[test]
fn leaving_a_server_forgets_its_profiles() {
    let (mut cache, now) = known();
    cache.start_profile(ADA, None, now);
    happens(&mut cache, "GUILD_DELETE", &json!({"id": "100"}));
    assert_eq!(cache.profile(ADA, FIRST), None);
    assert_eq!(bio(&cache, None), Some("everywhere"));
    let profile = cache.profile(ADA, None).unwrap();
    assert_eq!(profile.mutual_guilds.len(), 1);
    assert_eq!(profile.mutual_guilds.first().map(|guild| guild.id), SECOND);
}

#[test]
fn someone_you_unfriend_is_no_longer_a_mutual_friend() {
    for (name, kind) in [("RELATIONSHIP_REMOVE", 1), ("RELATIONSHIP_ADD", 2)] {
        let (mut cache, _) = known();
        happens(&mut cache, name, &json!({"id": "3", "type": kind}));
        let shown = cache.profile(ADA, FIRST).unwrap();
        assert!(shown.mutual_friends.is_empty(), "{name}");
    }
}

#[test]
fn a_new_connection_keeps_profiles_but_asks_again() {
    let (mut cache, now) = known();
    cache.apply(&ready());
    assert_eq!(bio(&cache, FIRST), Some("only here"));
    assert!(cache.start_profile(ADA, FIRST, now));
}

#[test]
fn an_answer_from_before_you_saved_does_not_undo_it() {
    let (mut cache, now) = (Cache::default(), Instant::now());
    cache.apply(&ready());
    for place in [None, FIRST] {
        cache.start_profile(ME, place, now);
    }
    cache.set_own_profile_text(None, text("saved"));
    cache.set_own_profile_text(FIRST, text("saved here"));
    for place in [None, FIRST] {
        cache.set_profile(ME, place, page("before", "before here"), now);
    }
    let bio = |place| cache.profile(ME, place).unwrap().bio();
    assert_eq!((bio(None), bio(FIRST)), (Some("saved"), Some("saved here")));
    assert!(
        cache.start_profile(ME, None, now),
        "the rest is still missing"
    );
}

#[test]
fn a_banner_changed_on_another_device_is_asked_for_again() {
    let (mut cache, now) = known();
    cache.start_profile(ME, None, now);
    happens(&mut cache, "USER_UPDATE", &user("1", "renamed"));
    assert!(!cache.start_profile(ME, None, now), "a name is not in it");
    let changed = json!({"id": "1", "username": "renamed", "banner": "new"});
    happens(&mut cache, "USER_UPDATE", &changed);
    assert!(cache.start_profile(ME, None, now));
    assert!(!cache.start_profile(ADA, FIRST, now));
}

#[test]
fn a_late_response_does_not_restore_a_denied_profile() {
    let (mut cache, now) = known();
    let retry = now + FRESH_FOR;
    assert!(cache.start_profile(ADA, FIRST, retry));
    let later = retry + Duration::from_secs(1);
    assert!(cache.start_profile(ADA, SECOND, later));
    cache.profile_denied(ADA, SECOND, later);
    cache.set_profile(ADA, FIRST, page("stale", "stale here"), retry);
    assert_eq!(cache.profile(ADA, FIRST), None);
    assert_eq!(cache.profile(ADA, SECOND), None);
}

#[test]
fn profile_cache_does_not_follow_an_account_change() {
    let (mut cache, _) = known();
    happens(
        &mut cache,
        "READY",
        &json!({
            "user":user("9","someone"), "session_id":"other", "guilds":[]
        }),
    );
    assert!(cache.profile(ADA, FIRST).is_none());
}

#[test]
fn a_reconnect_keeps_the_request_for_an_open_card() {
    let (mut cache, now) = known();
    assert!(cache.start_profile(ADA, SECOND, now));
    cache.apply(&ready());
    assert!(!cache.start_profile(ADA, SECOND, now));
    cache.set_profile(ADA, SECOND, page("shared", "local"), now);
    assert_eq!(bio(&cache, SECOND), Some("local"));
    assert_eq!(bio(&cache, FIRST), Some("only here"));
}

#[test]
fn restored_profiles_keep_each_servers_details_and_refresh_immediately() {
    let (mut cache, now) = known();
    assert!(cache.start_profile(ADA, SECOND, now));
    cache.set_profile(ADA, SECOND, page("everywhere", "second"), now);
    assert!(cache.start_profile(ADA, None, now));
    let later = now + FRESH_FOR;
    assert!(cache.start_profile(ADA, FIRST, later));
    let bytes = serde_json::to_vec(&cache.profiles.saved()).unwrap();
    cache.profiles = serde_json::from_slice::<SavedProfiles>(&bytes)
        .unwrap()
        .restore();

    cache.set_profile(ADA, FIRST, page("old", "late"), later);
    assert_eq!(
        cache.profile(ADA, FIRST),
        Some(&page("everywhere", "only here"))
    );
    assert_eq!(
        cache.profile(ADA, SECOND),
        Some(&page("everywhere", "second"))
    );
    assert_eq!(bio(&cache, None), Some("everywhere"));
    assert!(cache.profile(ADA, None).unwrap().guild_member.is_none());
    for place in [FIRST, SECOND, None] {
        assert!(cache.start_profile(ADA, place, now));
    }
    cache.set_profile(ADA, SECOND, page("updated", "second"), now);
    assert_eq!(bio(&cache, None), Some("updated"));
    assert_eq!(bio(&cache, FIRST), Some("only here"));
}

#[test]
fn saved_profiles_exclude_denied_and_pending_only_cards() {
    let (mut cache, now) = known();
    assert!(cache.start_profile(ADA, SECOND, now));
    cache.profile_denied(ADA, SECOND, now);
    assert!(cache.start_profile(ME, None, now));
    assert!(cache.profiles.saved().0.is_empty());
}
