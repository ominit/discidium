use serde_json::json;

use super::super::tests::{event, user};
use super::RailDrop::{After, Before, Into};
use super::RailKey::Folder;
use super::*;

fn guild(id: u64) -> RailKey {
    RailKey::Guild(GuildId::new(id))
}

fn folder(id: i64, ids: &[u64]) -> GuildFolder {
    GuildFolder {
        id: Some(id),
        name: Some(format!("Folder {id}")),
        color: Some(0x445566),
        guilds: ids.iter().copied().map(GuildId::new).collect(),
    }
}

fn cache(folders: Option<Vec<GuildFolder>>) -> Cache {
    let mut cache = Cache::default();
    let guilds = (1..=5)
        .map(|id| json!({"id": id.to_string(), "unavailable": id == 2}))
        .collect::<Vec<_>>();
    cache.apply(&event(
        "READY",
        &json!({
            "user": user("10", "me"), "session_id": "s", "guilds": guilds,
        }),
    ));
    cache.set_settings(UserSettings {
        folders,
        ..UserSettings::default()
    });
    cache
}

fn order(cache: &Cache) -> Vec<RailKey> {
    cache
        .rail()
        .into_iter()
        .map(|item| match item {
            RailEntry::Guild(guild) => RailKey::Guild(guild.id),
            RailEntry::Folder { folder, .. } => Folder(folder.id.unwrap()),
        })
        .collect()
}

#[test]
fn rail_without_settings_uses_ready_order_without_reordering_the_gateway() {
    let mut cache = cache(None);
    assert!(!cache.move_rail_item(guild(1), Before(guild(2)), false));
    assert!(cache.settings().folders.is_none());
    assert!(cache.move_rail_item(guild(5), Before(guild(2)), false));
    assert_eq!(order(&cache), [1, 5, 2, 3, 4].map(guild));
    assert_eq!(cache.guild_order, [1, 2, 3, 4, 5].map(GuildId::new));
    assert!(cache.guild(GuildId::new(2)).unwrap().unavailable);
}

#[test]
fn unfiled_guilds_precede_the_folders_newest_first() {
    let mut cache = cache(Some(vec![
        folder(7, &[1, 99, 2]),
        folder(8, &[98]),
        loose(GuildId::new(3)),
    ]));
    assert_eq!(order(&cache), [guild(5), guild(4), Folder(7), guild(3)]);
    assert!(cache.move_rail_item(Folder(7), Before(guild(4)), false));
    assert!(cache.move_rail_item(guild(5), After(Folder(7)), false));
    assert_eq!(order(&cache), [Folder(7), guild(5), guild(4), guild(3)]);
    assert_eq!(
        cache.settings().folders.as_deref().unwrap(),
        [
            folder(7, &[1, 99, 2]),
            loose(GuildId::new(5)),
            loose(GuildId::new(4)),
            folder(8, &[98]),
            loose(GuildId::new(3)),
        ]
    );
}

#[test]
fn guilds_can_move_within_across_into_and_out_of_folders() {
    let mut cache = cache(Some(vec![
        folder(7, &[1, 2]),
        folder(8, &[3]),
        GuildFolder {
            guilds: vec![GuildId::new(4), GuildId::new(5)],
            ..GuildFolder::default()
        },
    ]));
    assert!(cache.move_rail_item(guild(1), After(guild(2)), false));
    assert!(cache.move_rail_item(guild(3), Before(guild(1)), false));
    assert!(cache.move_rail_item(guild(4), Into(7), false));
    assert_eq!(
        cache.settings().folders.as_deref().unwrap(),
        [folder(7, &[2, 3, 1, 4]), loose(GuildId::new(5)),]
    );
    assert!(cache.move_rail_item(guild(3), After(Folder(7)), false));
    assert_eq!(
        cache.settings().folders.as_deref().unwrap(),
        [
            folder(7, &[2, 1, 4]),
            loose(GuildId::new(3)),
            loose(GuildId::new(5)),
        ]
    );
}

#[test]
fn stale_nested_and_unchanged_rail_drops_leave_the_snapshot_alone() {
    let mut cache = cache(Some(vec![
        folder(7, &[1, 99, 2]),
        folder(8, &[98]),
        folder(9, &[3]),
    ]));
    let version = cache.version();
    for (source, destination) in [
        (Folder(7), Before(Folder(7))),
        (Folder(7), Into(9)),
        (Folder(7), After(guild(3))),
        (Folder(7), Before(Folder(9))),
        (guild(4), Before(guild(4))),
        (guild(2), Into(7)),
        (guild(1), Before(guild(2))),
        (guild(1), Before(guild(99))),
        (guild(99), After(guild(1))),
        (guild(1), Into(8)),
        (Folder(8), After(Folder(9))),
        (guild(1), Into(55)),
        (guild(55), After(Folder(9))),
    ] {
        assert!(
            !cache.move_rail_item(source, destination, true),
            "{source:?} {destination:?}"
        );
    }
    assert_eq!(cache.version(), version);
    assert!(cache.next_rail_save().is_none());
}

#[test]
fn a_late_gateway_echo_does_not_undo_a_newer_rail_save() {
    let mut cache = cache(None);
    assert!(cache.move_rail_item(guild(1), After(guild(2)), true));
    let (first, mut echo) = cache.next_rail_save().unwrap();
    assert!(cache.move_rail_item(guild(5), Before(guild(2)), true));
    echo.data_version = Some(1);
    cache.update_settings(echo.clone(), true);
    assert_eq!(order(&cache), [5, 2, 1, 3, 4].map(guild));
    cache.finish_rail_save(first, true, Some(1));
    let (second, _) = cache.next_rail_save().unwrap();
    cache.finish_rail_save(second, true, Some(2));
    cache.update_settings(echo, true);
    assert_eq!(order(&cache), [5, 2, 1, 3, 4].map(guild));
}
