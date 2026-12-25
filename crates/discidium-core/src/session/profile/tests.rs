use discidium_replay::{FakeDiscord, Recording};

use super::super::tests::{connected, wait_for};
use super::*;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

async fn saved(
    kind: AccountKind,
    guild: Option<GuildId>,
    changes: ProfileChanges,
) -> (Vec<(String, Value)>, Session) {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, mut events) = connected(&fake, kind).await;
    session.save_profile(guild, &changes);
    let event = wait_for(&mut events, |event| {
        matches!(event, ClientEvent::ProfileSaved { .. })
    })
    .await;
    assert!(
        matches!(event, ClientEvent::ProfileSaved { problem: None }),
        "{event:?}"
    );
    let sent = fake
        .requests()
        .into_iter()
        .filter(|request| request.method == "PATCH")
        .map(|request| (request.path, request.body.unwrap()))
        .collect();
    (sent, session)
}

fn everything() -> ProfileChanges {
    ProfileChanges {
        name: Some(Some("New name".to_owned())),
        avatar: Some(Picture::new(PNG.to_vec())),
        banner: Some(None),
        about: Some("Hello".to_owned()),
        pronouns: Some(String::new()),
        accent: Some(Some(0x00ff_8800)),
    }
}

#[tokio::test]
async fn the_name_and_picture_go_to_the_account_and_the_rest_to_the_profile() {
    let (sent, session) = saved(AccountKind::User, None, everything()).await;
    let picture = "data:image/png;base64,iVBORw0KGgpyZXN0";
    assert_eq!(
        sent,
        [
            (
                "/users/@me".to_owned(),
                json!({"global_name": "New name", "avatar": picture})
            ),
            (
                "/users/@me/profile".to_owned(),
                json!({"banner": null, "bio": "Hello", "pronouns": "", "accent_color": 0x00ff_8800})
            ),
        ]
    );
    let cache = session.cache();
    let me = cache.me().unwrap();
    assert_eq!(
        (me.display_name(), me.accent_color),
        ("New name", Some(0x00ff_8800))
    );
    assert_eq!(cache.profile(me.id, None).unwrap().bio(), Some("Hello"));
}

#[tokio::test]
async fn a_server_profile_only_changes_that_server() {
    let changes = ProfileChanges {
        pronouns: Some("they/them".to_owned()),
        ..ProfileChanges::default()
    };
    let guild = GuildId::new(2000);
    let (sent, session) = saved(AccountKind::User, Some(guild), changes).await;
    let path = "/guilds/2000/profile/@me".to_owned();
    assert_eq!(sent, [(path, json!({"pronouns": "they/them"}))]);
    let cache = session.cache();
    let me = cache.me().unwrap().id;
    assert!(cache.profile(me, None).is_none());
    assert_eq!(
        cache.profile(me, Some(guild)).unwrap().pronouns(),
        Some("they/them")
    );
}

#[tokio::test]
async fn bots_change_everything_through_their_account() {
    let changes = ProfileChanges {
        banner: Some(Picture::new(PNG.to_vec())),
        ..ProfileChanges::default()
    };
    let (sent, _) = saved(AccountKind::Bot, None, changes).await;
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "/users/@me");
    assert!(sent[0].1["banner"].is_string());
}

#[test]
fn only_pictures_discord_accepts_are_taken() {
    assert!(Picture::new(b"GIF89a".to_vec()).is_some());
    assert!(Picture::new(b"RIFF1234WEBPVP8 ".to_vec()).is_some());
    assert!(Picture::new(b"<svg></svg>".to_vec()).is_none());
}
