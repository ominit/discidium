use serde_json::json;

use super::*;
use crate::plugins::{CLEAN_LINKS, DND_IDLE, Saved, WHO_REACTED};

#[test]
fn round_trips_through_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::at(dir.path().join("nested").join("settings.json"));
    assert_eq!(store.load(), Settings::default());
    let changed = Settings {
        compact: true,
        show_music: false,
        plugins: SavedPlugins::from([(
            DND_IDLE.to_owned(),
            Saved {
                on: true,
                hold: false,
                status_paused: false,
                values: BTreeMap::from([("after".to_owned(), json!("15"))]),
            },
        )]),
        ..Settings::default()
    };
    store.save(&changed);
    assert_eq!(store.load(), changed);
}

#[test]
fn fills_in_missing_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::write(&path, r#"{"silent_typing": true}"#).unwrap();
    let loaded = Store::at(path).load();
    assert!(loaded.silent_typing);
    assert!(loaded.reply_pings);
    assert!(loaded.show_music);
}

#[test]
fn silent_typing_from_before_the_button_shows_the_button() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::write(&path, r#"{"silent_typing": true}"#).unwrap();
    assert!(Store::at(path).load().typing_button);
}

#[test]
fn settings_from_before_plugins_carry_over() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let old = json!({
        "compact": true,
        "clean_links": true,
        "who_reacted": false,
        "dnd_idle": true,
        "idle_minutes": 30,
        "push_while_idle": false,
    });
    std::fs::write(&path, old.to_string()).unwrap();
    let store = Store::at(path);
    let loaded = store.load();
    assert!(loaded.compact);
    let on = |id: &str| loaded.plugins[id].on;
    assert!(on(CLEAN_LINKS) && on(DND_IDLE) && !on(WHO_REACTED));
    let idle = &loaded.plugins[DND_IDLE].values;
    assert_eq!(
        (&idle["after"], &idle["phone"]),
        (&json!("30"), &json!(false))
    );
    store.save(&loaded);
    assert_eq!(store.load(), loaded);
}
