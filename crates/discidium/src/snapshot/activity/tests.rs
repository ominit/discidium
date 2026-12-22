use serde_json::json;

use super::{line, played};

#[test]
fn describes_what_someone_is_doing() {
    let shown = |activity: serde_json::Value| line(&activity);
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
    assert_eq!(shown(json!({"type": 4, "state": ""})), None);
    assert_eq!(shown(json!({"type": 99, "name": "x"})), None);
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
