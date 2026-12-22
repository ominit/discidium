use super::*;

#[test]
fn round_trips_through_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::at(dir.path().join("nested").join("settings.json"));
    assert_eq!(store.load(), Settings::default());
    let changed = Settings {
        dnd_idle: true,
        idle_minutes: 15,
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
    assert_eq!(loaded.idle_minutes, 10);
}

#[test]
fn silent_typing_from_before_the_button_shows_the_button() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::write(&path, r#"{"silent_typing": true}"#).unwrap();
    assert!(Store::at(path).load().typing_button);
}
