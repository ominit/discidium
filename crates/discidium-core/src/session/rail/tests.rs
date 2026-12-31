use discidium_model::GuildId;
use discidium_model::gateway::Event;
use discidium_replay::{FakeDiscord, Recording};
use serde_json::json;

use super::super::tests::{WAIT, connected, wait_for};
use super::*;
use crate::RailDrop::{After, Before, Into};
use crate::RailKey::{Folder, Guild};

const PATH: &str = "/users/@me/settings-proto/1";

fn patches(fake: &FakeDiscord) -> Vec<UserSettings> {
    fake.requests()
        .into_iter()
        .filter(|request| request.method == "PATCH" && request.path == PATH)
        .map(|request| {
            UserSettings::from_proto(request.body.unwrap()["settings"].as_str().unwrap()).unwrap()
        })
        .collect()
}

fn failed(event: &ClientEvent) -> bool {
    matches!(event, ClientEvent::RequestFailed { action, .. } if action == "save the server order")
}

#[tokio::test]
async fn a_rail_move_updates_the_snapshot_and_only_patches_folders() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, _) = connected(&fake, AccountKind::User).await;
    let before = session.cache().settings().clone();
    let id = GuildId::new(2000);
    assert!(!session.move_rail_item(Guild(id), Before(Folder(42))));
    assert!(session.move_rail_item(Guild(id), Into(42)));
    let after = session.cache().settings().clone();
    assert_eq!(before.custom_status, after.custom_status);
    let mut expected = before.folders.unwrap().pop().unwrap();
    expected.guilds.push(id);
    assert_eq!(after.folders.as_deref(), Some([expected].as_slice()));
    assert!(
        fake.wait_until(WAIT, |fake| !patches(fake).is_empty())
            .await
    );
    assert_eq!(
        patches(&fake),
        [UserSettings {
            folders: after.folders,
            ..UserSettings::default()
        }]
    );
}

#[tokio::test]
async fn rapid_rail_moves_save_in_order_and_roll_back_to_the_last_success() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let release = fake.hold_response("PATCH", PATH);
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    assert!(session.move_rail_item(Guild(GuildId::new(2000)), After(Folder(42))));
    let first = session.cache().settings().folders.clone();
    assert!(fake.wait_until(WAIT, |fake| patches(fake).len() == 1).await);
    fake.respond("PATCH", PATH, 400, json!({"message": "no"}));
    assert!(session.move_rail_item(Guild(GuildId::new(4000)), After(Guild(GuildId::new(6000)))));
    let second = session.cache().settings().folders.clone();
    session
        .shared
        .cache_mut()
        .set_custom_status(Some("reading".to_owned()));
    release.send(()).unwrap();
    wait_for(&mut events, failed).await;
    let saved = patches(&fake);
    assert_eq!(saved[0].folders, first);
    assert_eq!(saved[1].folders, second);
    assert_ne!(first, second);
    assert_eq!(session.cache().settings().folders, first);
    assert_eq!(session.cache().custom_status(), Some("reading"));
}

#[tokio::test]
async fn failed_rail_moves_do_not_undo_later_edits_or_restore_an_unsaved_order() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    for _ in 0..2 {
        fake.respond("PATCH", PATH, 400, json!({"message": "no"}));
    }
    let first = fake.hold_response("PATCH", PATH);
    let second = fake.hold_response("PATCH", PATH);
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    let original = session.cache().settings().folders.clone();
    assert!(session.move_rail_item(Folder(42), Before(Guild(GuildId::new(2000)))));
    assert!(session.move_rail_item(Guild(GuildId::new(2000)), Into(42)));
    let latest = session.cache().settings().folders.clone();
    assert_ne!(original, latest);
    first.send(()).unwrap();
    wait_for(&mut events, failed).await;
    assert_eq!(session.cache().settings().folders, latest);
    second.send(()).unwrap();
    wait_for(&mut events, failed).await;
    assert_eq!(session.cache().settings().folders, original);
}

#[tokio::test]
async fn a_failed_rail_move_keeps_a_newer_gateway_update() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let release = fake.hold_response("PATCH", PATH);
    fake.respond("PATCH", PATH, 400, json!({"message": "no"}));
    let (session, mut events) = connected(&fake, AccountKind::User).await;
    assert!(session.move_rail_item(Guild(GuildId::new(2000)), Into(42)));
    assert!(fake.wait_until(WAIT, |fake| patches(fake).len() == 1).await);
    let remote = UserSettings {
        folders: Some(vec![]),
        ..UserSettings::default()
    };
    fake.dispatch(
        "USER_SETTINGS_PROTO_UPDATE",
        json!({
            "settings": {"type": 1, "proto": remote.to_proto()}, "partial": true,
        }),
    );
    wait_for(&mut events, |event| {
        matches!(event, ClientEvent::Gateway(event) if matches!(&**event, Event::UserSettingsProtoUpdate(_)))
    }).await;
    release.send(()).unwrap();
    wait_for(&mut events, failed).await;
    assert_eq!(session.cache().settings().folders, remote.folders);
}

#[tokio::test]
async fn bots_keep_rail_moves_local() {
    let fake = FakeDiscord::start(&Recording::demo()).await.unwrap();
    let (session, _) = connected(&fake, AccountKind::Bot).await;
    assert!(session.move_rail_item(Guild(GuildId::new(2000)), Into(42)));
    assert_eq!(session.cache().rail().len(), 1);
    assert!(session.cache().next_rail_save().is_none());
    assert!(patches(&fake).is_empty());
}
