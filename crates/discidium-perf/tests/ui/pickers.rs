use rune::Key;
use serde_json::json;

use crate::chat::Chat;

#[test]
fn search_and_pick_emoji() {
    let mut chat = Chat::open().unwrap();
    chat.click("emoji-button").unwrap();
    chat.until("picker history", |ui| {
        ui.state
            .client()
            .unwrap()
            .session
            .cache()
            .favorite_gifs()
            .is_some()
    })
    .unwrap();
    chat.click("emoji-search").unwrap();
    chat.settle();

    chat.measure(32, |chat| {
        chat.type_text("heart");
        chat.press(Key::Down);
        chat.press(Key::Up);
        chat.press(Key::Enter);
        chat.click("emoji-button").unwrap();
        chat.click("emoji-search").unwrap();
        chat.type_text("ferris");
        chat.press(Key::Enter);
    });
    let client = chat.ui.state.client().unwrap();
    assert!(client.emoji.is_none());
    assert!(client.composer.text.starts_with("❤️"));
    assert_eq!(client.composer.pills().next().unwrap().1, "<:ferris:7002>");
}

#[test]
fn browse_and_pick_gif() {
    let mut chat = Chat::open().unwrap();
    chat.click("emoji-button").unwrap();
    chat.click("picker-gifs").unwrap();
    chat.until("GIF categories", |ui| ui.find("gif-category-0").is_some())
        .unwrap();
    let replay = chat.ui.state.replay_server().unwrap();
    let requests = replay.requests();
    let locale = requests
        .iter()
        .find_map(|request| request.path.strip_prefix("/gifs/trending?locale="))
        .unwrap()
        .split('&')
        .next()
        .unwrap();
    let gifs: Vec<_> = (0..48)
        .map(|id| {
            json!({
                "id": id.to_string(), "title": format!("Cat {id}"),
                "url": format!("https://example.com/gifs/{id}"),
                "gif_src": format!("https://example.com/gifs/{id}.gif"),
                "width": 320, "height": 180 + id % 5 * 32,
            })
        })
        .collect();
    replay.respond(
        "GET",
        &format!("/gifs/search?q=cats&media_format=webm&locale={locale}"),
        200,
        json!(gifs),
    );
    chat.click("gif-category-0").unwrap();
    chat.until("cat GIFs", |ui| ui.find("gif-47").is_some())
        .unwrap();
    chat.settle();
    let grid = chat.ui.find("picker-grid").unwrap();
    assert!(chat.ui.find("gif-47").unwrap().1 > chat.ui.viewport().1);

    chat.measure(12, |chat| {
        chat.scroll_down(grid);
        chat.click("gif-47").unwrap();
    });
    assert!(chat.ui.state.client().unwrap().emoji.is_none());
    chat.until("GIF selection", |ui| {
        let requests = ui.state.replay_server().unwrap().requests();
        requests.iter().any(|request| {
            request.path == "/gifs/select"
                && request.body.as_ref() == Some(&json!({"id":"47","q":"cats"}))
        }) && requests.iter().any(|request| {
            request.path == "/channels/2101/messages"
                && request
                    .body
                    .as_ref()
                    .is_some_and(|body| body["content"] == "https://example.com/gifs/47")
        })
    })
    .unwrap();
}
