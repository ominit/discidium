use serde_json::json;

use super::{StatusLine, played, summary};

#[test]
fn describes_what_someone_is_doing() {
    let shown = |activity| summary(&[activity]).map(|line| line.label());
    assert_eq!(
        shown(json!({"type": 0, "name": "Celeste"})).as_deref(),
        Some("Playing Celeste")
    );
    assert_eq!(
        shown(json!({"type": 2, "name": "Spotify"})).as_deref(),
        Some("Listening to Spotify")
    );
    assert_eq!(
        shown(json!({"type": 4, "state": "reading", "emoji": {"name": "📚"}})).as_deref(),
        Some("📚 reading")
    );
    assert_eq!(
        shown(json!({"type": 4, "state": "hi", "emoji": {"name": "blob", "id": "7"}})).as_deref(),
        Some("hi")
    );
    assert_eq!(
        summary(&[json!({"type": 2, "name":"Spotify", "details":"  "})]),
        Some(StatusLine::Song {
            emoji: None,
            name: "Spotify".to_owned(),
        })
    );
    assert_eq!(shown(json!({"type": 4, "state": ""})), None);
    assert_eq!(shown(json!({"type": 99, "name": "x"})), None);
}

#[test]
fn games_win_over_songs_and_both_win_over_written_statuses() {
    let song = json!({"type":2, "name":"Spotify", "state":"Ada, Grace", "details":"Night Drive"});
    let status = json!({"type":4, "state":"tea first"});
    let game = json!({"type":0, "name":"Celeste"});
    for activities in [
        [song.clone(), status.clone(), game.clone()],
        [status.clone(), game.clone(), song.clone()],
        [game, song.clone(), status.clone()],
    ] {
        assert_eq!(summary(&activities).unwrap().label(), "Playing Celeste");
    }
    for activities in [[status.clone(), song.clone()], [song, status]] {
        assert_eq!(
            summary(&activities).unwrap().label(),
            "Listening to Ada, Grace"
        );
    }
}

#[test]
fn reads_what_someone_is_playing() {
    let game = played(&json!({
        "type": 0,
        "name": "Celeste",
        "details": "Chapter 3",
        "timestamps": {"start": "1700000000000"},
        "application_id": "42",
        "assets": {"large_image": "77"},
    }))
    .unwrap();
    assert_eq!(game.detail.as_deref(), Some("Chapter 3"));
    assert_eq!(game.since_ms, Some(1_700_000_000_000));
    assert_eq!(
        game.image.as_deref(),
        Some("https://cdn.discordapp.com/app-assets/42/77.png")
    );
    let picture = |asset: &str| {
        played(&json!({"type": 2, "name": "x", "assets": {"large_image": asset}}))
            .unwrap()
            .image
    };
    assert_eq!(
        picture("mp:external/abc/https/a.png").as_deref(),
        Some("https://media.discordapp.net/external/abc/https/a.png")
    );
    assert_eq!(
        picture("spotify:ab12").as_deref(),
        Some("https://i.scdn.co/image/ab12")
    );
    assert_eq!(picture("77"), None);
}

#[test]
fn a_spotify_song_has_a_length_and_a_link() {
    let song = json!({
        "type": 2,
        "name": "Spotify",
        "details": "Night Drive",
        "state": "The Compilers",
        "sync_id": "3nIghtDr1veC0mp1lers22",
        "party": {"id": "spotify:1002"},
        "timestamps": {"start": 1_000, "end": "209000"},
    });
    let shown = played(&song).unwrap();
    assert_eq!(shown.until_ms, Some(209_000));
    assert!(shown.on_spotify);
    assert_eq!(
        shown.track.as_deref(),
        Some("https://open.spotify.com/track/3nIghtDr1veC0mp1lers22")
    );
    assert!(shown.moves_at(208_999));
    assert!(!shown.moves_at(209_000));
}

#[test]
fn only_real_spotify_songs_get_a_link() {
    let track = |sync: &str, party: &str| {
        played(&json!({
            "type": 2, "name": "Spotify", "sync_id": sync, "party": {"id": party},
        }))
        .unwrap()
        .track
    };
    assert_eq!(track("3nIghtDr1veC0mp1lers22", "other:1"), None);
    assert_eq!(track("../../evil?a=bcdefghijk", "spotify:1"), None);
    assert_eq!(track("short", "spotify:1"), None);
}

#[test]
fn a_status_without_words_does_not_hide_the_game() {
    let game = json!({"type": 0, "name": "Celeste"});
    let shown = |status| summary(&[status, game.clone()]).map(|line| line.label());
    assert_eq!(
        shown(json!({"type": 4, "emoji": {"name": "leaf", "id": "7"}})).as_deref(),
        Some("Playing Celeste")
    );
    assert_eq!(
        shown(json!({"type": 4, "emoji": {"name": "🍃"}})).as_deref(),
        Some("🍃 Playing Celeste")
    );
    assert_eq!(
        shown(json!({"type": 4, "state": "reading"})).as_deref(),
        Some("Playing Celeste")
    );
    assert_eq!(
        summary(&[json!({"type": 4, "emoji": {"name": "🍃"}})]),
        Some(StatusLine::Words("🍃".to_owned()))
    );
}

#[test]
fn only_games_are_marked_as_games() {
    let game = json!({"type": 0, "name": "Celeste"});
    let marked = |emoji: Option<&str>| {
        Some(StatusLine::Game {
            emoji: emoji.map(str::to_owned),
            name: "Celeste".to_owned(),
        })
    };
    let leaf = json!({"type": 4, "emoji": {"name": "🍃"}});
    assert_eq!(summary(std::slice::from_ref(&game)), marked(None));
    assert_eq!(summary(&[leaf.clone(), game]), marked(Some("🍃")));
    let words = |activities: &[serde_json::Value]| match summary(activities) {
        Some(StatusLine::Words(words)) => words,
        other => panic!("{other:?} is not plain words"),
    };
    let music = json!({"type": 2, "name": "Spotify", "details": "Night Drive", "state":"  "});
    let song = summary(&[leaf, music]).unwrap();
    assert_eq!(song.label(), "🍃 Listening to Night Drive");
    assert_eq!(
        song,
        StatusLine::Song {
            emoji: Some("🍃".to_owned()),
            name: "Night Drive".to_owned(),
        }
    );
    let typed = json!({"type": 4, "state": "Playing Celeste"});
    assert_eq!(words(&[typed]), "Playing Celeste");
    let stream = json!({"type": 1, "details": "Speedrun"});
    assert_eq!(words(&[stream]), "Streaming Speedrun");
}

#[test]
fn games_keep_an_icon_as_backup_for_their_activity_art() {
    let game = |large: &str, small: &str| {
        played(&json!({
            "type": 0, "name": "Stack", "application_id": 42,
            "assets": {"large_image": large, "small_image": small}
        }))
        .unwrap()
    };
    let both = game("123", "456");
    assert_eq!(
        both.image.as_deref(),
        Some("https://cdn.discordapp.com/app-assets/42/123.png")
    );
    assert_eq!(both.game_icon.unwrap().get(), 42);
    let small = game("missing", "456");
    assert_eq!(
        small.image.as_deref(),
        Some("https://cdn.discordapp.com/app-assets/42/456.png")
    );
    assert_eq!(small.game_icon.unwrap().get(), 42);
    assert_eq!(game("", "").game_icon.unwrap().get(), 42);
    for activity in [
        json!({"type": 0, "name": "Stack", "application_id": "0"}),
        json!({"type": 2, "name": "Music", "application_id": "42"}),
    ] {
        assert!(played(&activity).unwrap().game_icon.is_none());
    }
}
