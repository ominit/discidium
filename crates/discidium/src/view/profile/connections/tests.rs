use super::*;

fn connected(service: &str, id: Option<&str>, name: &str) -> ConnectedAccount {
    ConnectedAccount {
        service: service.into(),
        id: id.map(str::to_owned),
        name: name.into(),
        verified: Some(false),
    }
}

#[test]
fn connections_use_a_public_handle_or_a_service_id_not_the_display_name() {
    let github = connected("github", None, "ada-example");
    let music = connected("spotify", Some("music_12"), "Music & Games");
    assert_eq!(
        destination(&github).as_deref(),
        Some("https://github.com/ada-example")
    );
    assert_eq!(
        destination(&music).as_deref(),
        Some("https://open.spotify.com/user/music_12")
    );
}

#[test]
fn connections_without_a_known_profile_link_stay_plain() {
    for account in [
        connected("github", None, "name/other"),
        connected("steam", None, "Cool Name"),
        connected("youtube", Some("../other"), "Channel"),
        connected("unknown", Some("123"), "name"),
    ] {
        assert_eq!(destination(&account), None);
    }
    assert_eq!(brand("unknown").0, "unknown");
}
