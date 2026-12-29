use discidium_core::model::Message;
use discidium_core::model::gateway::Event;
use discidium_replay::Recording;
use serde_json::{Value, json};

use super::*;
use crate::demo;

const HELP: ChannelId = ChannelId::new(2102);

fn user(id: u64) -> Value {
    json!({"id": id.to_string(), "username": format!("user{id}"), "avatar": format!("face{id}")})
}

fn avatar(id: u64) -> String {
    let user: User = serde_json::from_value(user(id)).unwrap();
    user.avatar_url(AVATAR_SIZE).unwrap()
}

fn emoji(id: u64) -> String {
    markdown::Emoji::url_for(id, false)
}

fn message(id: u64, author: u64, extra: Value) -> Message {
    let mut message = json!({
        "id": id.to_string(), "channel_id": "2102", "type": 0, "content": "", "timestamp": "",
        "author": user(author),
    });
    let fields = message.as_object_mut().unwrap();
    fields.extend(extra.as_object().unwrap().clone());
    serde_json::from_value(message).unwrap()
}

fn cache(newest_first: Vec<Message>) -> Cache {
    let mut cache = demo::cache(&Recording::demo());
    cache.reset_messages(HELP);
    cache.merge_history(HELP, newest_first, true);
    cache
}

fn urls(cache: &Cache) -> Vec<String> {
    let images = tail_images(cache, HELP);
    images.into_iter().map(|(url, _)| url).collect()
}

#[test]
fn small_pictures_are_listed_without_attachments_stickers_or_embeds() {
    let picture = json!({
        "url": "https://example.com/a.png", "proxy_url": "https://example.com/a.png",
        "width": 400, "height": 400,
    });
    let cache = cache(vec![message(
        9000,
        7001,
        json!({
            "content": "<:wave:501>",
            "referenced_message": message(8000, 7002, json!({"content": "<:old:599>"})),
            "reactions": [{"emoji": {"id": "502", "name": "ok"}, "count": 1, "me": false}],
            "attachments": [{
                "id": "1", "filename": "a.png", "size": 9, "content_type": "image/png",
                "url": "https://example.com/a.png", "width": 400, "height": 400,
            }],
            "embeds": [{"type": "image", "url": "https://example.com", "thumbnail": picture}],
            "sticker_items": [{"id": "77", "name": "hi", "format_type": 1}],
        }),
    )]);
    assert_eq!(
        urls(&cache),
        [avatar(7001), avatar(7002), emoji(501), emoji(502)]
    );
}

#[test]
fn only_the_newest_messages_count_and_they_come_first() {
    let ids = 0..MESSAGES as u64 + 5;
    let history = ids
        .rev()
        .map(|n| message(9000 + n, 7000 + n, json!({})))
        .collect();
    let expected: Vec<String> = (5..MESSAGES as u64 + 5)
        .rev()
        .map(|n| avatar(7000 + n))
        .collect();
    assert_eq!(urls(&cache(history)), expected);
}

#[test]
fn a_wall_of_emoji_is_cut_off() {
    let wall: String = (1..=200).map(|id| format!("<:e:{id}>")).collect();
    let cache = cache(vec![message(9000, 7001, json!({"content": wall}))]);
    let urls = urls(&cache);
    assert_eq!(urls.len(), IMAGES);
    assert_eq!(urls[..2], [avatar(7001), emoji(1)]);
}

#[test]
fn nothing_of_a_blocked_person_is_listed() {
    let mut cache = cache(vec![
        message(9001, 7002, json!({"content": "<:no:501>"})),
        message(
            9000,
            7001,
            json!({
                "content": "<@7002> <:yes:502>",
                "mentions": [user(7002)],
                "referenced_message": message(8000, 7002, json!({})),
            }),
        ),
    ]);
    assert!(urls(&cache).contains(&avatar(7002)));
    let data = json!({"id": "7002", "type": 2, "user": user(7002)}).to_string();
    let data = serde_json::value::RawValue::from_string(data).unwrap();
    cache.apply(&Event::parse("RELATIONSHIP_ADD", &data).unwrap());
    assert_eq!(urls(&cache), [avatar(7001), emoji(502)]);
}
