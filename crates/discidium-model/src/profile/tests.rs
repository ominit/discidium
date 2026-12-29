use serde_json::json;

use super::*;

const USER: UserId = UserId::new(7);
const GUILD: GuildId = GuildId::new(9);

fn read(value: serde_json::Value) -> Profile {
    serde_json::from_value(value).unwrap()
}

#[test]
fn a_server_profile_wins_over_the_main_one() {
    let profile = read(json!({
        "user": {"id": "7", "username": "ada", "banner": "main", "accent_color": 1},
        "user_profile": {"bio": "main bio", "banner": "main", "accent_color": 2, "theme_colors": [3, 4]},
        "guild_member_profile": {"guild_id": "9", "bio": "", "banner": "here", "theme_colors": [5, 6]},
    }));
    assert_eq!(profile.bio(), Some("main bio"));
    assert_eq!(profile.accent_color(), Some(2));
    assert_eq!(profile.theme_colors(), Some([5, 6]));
    assert_eq!(
        profile.banner_url(USER, Some(GUILD), 512).as_deref(),
        Some("https://cdn.discordapp.com/guilds/9/users/7/banners/here.png?size=512")
    );
}

#[test]
fn a_plain_user_still_has_a_banner_and_color() {
    let user: ProfileUser =
        serde_json::from_value(json!({"id": "7", "banner": "b", "accent_color": 255})).unwrap();
    let profile = Profile::from(user);
    assert_eq!(profile.accent_color(), Some(255));
    assert_eq!(profile.theme_colors(), None);
    assert_eq!(
        profile.banner_url(USER, Some(GUILD), 512).as_deref(),
        Some("https://cdn.discordapp.com/banners/7/b.png?size=512")
    );
}

#[test]
fn odd_or_missing_values_are_left_out() {
    let profile = read(json!({
        "user_profile": {"theme_colors": [1], "accent_color": "red", "banner": null},
        "badges": [{"id": "x", "description": "Old badge"}, {"id": "y"}],
        "mutual_guilds": null,
    }));
    assert_eq!(profile.theme_colors(), None);
    assert_eq!(profile.accent_color(), None);
    assert_eq!(profile.banner_url(USER, None, 512), None);
    assert_eq!(profile.badges.len(), 1);
    assert!(
        profile
            .badges
            .iter()
            .all(|badge| badge.icon_url().is_none())
    );
    assert!(profile.mutual_guilds.is_empty());
}

#[test]
fn profile_connections_keep_their_names_when_optional_details_are_missing() {
    let profile = read(json!({"connected_accounts":[
        {"type":"spotify","name":"Ada","id":"example","verified":true},
        {"type":"github","name":"ada-example"},
        {"type":"other","name":"music","verified":null,"id":{}}
    ]}));
    let [spotify, github, other] = profile.connected_accounts.as_slice() else {
        panic!("expected all three connections");
    };
    assert_eq!(spotify.id.as_deref(), Some("example"));
    assert_eq!(spotify.verified, Some(true));
    assert_eq!(github.name, "ada-example");
    assert_eq!(github.verified, None);
    assert_eq!(other.name, "music");
    assert_eq!(other.id, None);
    assert_eq!(other.verified, None);
}
