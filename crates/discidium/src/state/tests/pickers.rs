use discidium_core::model::UserId;

use super::*;

const MESSAGES: &str = "/channels/2101/messages";

fn sent(h: &mut Harness) -> serde_json::Value {
    h.frames_until(|rt| !posted(rt, "POST", MESSAGES).is_empty());
    posted(&h.rt, "POST", MESSAGES).remove(0)
}

#[test]
fn picking_a_gif_sends_its_link_and_tells_discord() {
    let mut h = in_general();
    h.change(|state| state.composer_field().insert("half a thought"));
    h.click("gif-button");
    h.frames_until(|rt| rt.find("gif-category-0").is_some());
    h.click("gif-category-0");
    h.frames_until(|rt| rt.find("gif-0").is_some());
    let requests = h.state().backend.replay.as_ref().unwrap().requests();
    assert!(requests.iter().any(|request| {
        request
            .path
            .starts_with("/gifs/search?q=cats&media_format=webm")
    }));
    h.click("gif-0");
    assert_eq!(sent(&mut h)["content"], "https://example.com/gifs/1");
    h.frames_until(|rt| !posted(rt, "POST", "/gifs/select").is_empty());
    let picked = posted(&h.rt, "POST", "/gifs/select").remove(0);
    assert_eq!(picked, json!({"id": "1", "q": "cats"}));
    assert_eq!(h.state().client().unwrap().composer.text, "half a thought");
    assert!(h.rt.find("emoji-panel").is_none());
}

#[test]
fn typing_searches_for_gifs() {
    let mut h = in_general();
    h.click("gif-button");
    h.frames_until(|rt| rt.find("gif-category-0").is_some());
    h.change(|state| state.emoji_field().insert("crab"));
    h.frames_until(|rt| rt.find("gif-0").is_some());
    let searches = h
        .state()
        .backend
        .replay
        .as_ref()
        .unwrap()
        .requests()
        .iter()
        .filter(|request| request.path.starts_with("/gifs/search"))
        .count();
    assert_eq!(searches, 1);
}

#[test]
fn stickers_send_right_away() {
    let mut h = in_general();
    h.click("sticker-button");
    h.click("sticker-0");
    let message = sent(&mut h);
    assert_eq!(message["sticker_ids"], json!(["7101"]));
    assert_eq!(message["content"], "");
}

#[test]
fn the_picker_switches_between_tabs() {
    let mut h = in_general();
    h.click("emoji-button");
    assert!(h.rt.find("emoji-grid").is_some());
    h.click("picker-stickers");
    assert!(h.rt.find("sticker-0").is_some());
    h.click("picker-emoji");
    assert!(h.rt.find("emoji-grid").is_some());
}

#[test]
fn two_friends_make_a_group_and_one_opens_the_old_conversation() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let channels = "/users/@me/channels";
    h.click("new-conversation");
    h.click("invite-1001");
    h.click("group-create");
    h.frames_until(|rt| rt.state.client().unwrap().channel == Some(ChannelId::new(5000)));
    assert!(posted(&h.rt, "POST", channels).is_empty());

    h.click("friends-entry");
    h.click("new-conversation");
    h.click("invite-1001");
    h.click("invite-1002");
    h.click("group-create");
    h.frames_until(|rt| !posted(rt, "POST", channels).is_empty());
    assert_eq!(
        posted(&h.rt, "POST", channels).remove(0),
        json!({"recipients": ["1001", "1002"]})
    );
}

#[test]
fn friends_can_be_searched_and_removed_from_the_menu() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.frames_until(|rt| rt.find("friend-1002").is_some());
    h.change(|state| state.friend_search().insert("gra"));
    h.click("friend-search");
    assert!(h.rt.find("friend-1001").is_none());
    h.click("friend-more-1002");
    h.click("friend-remove");
    assert_eq!(
        h.state().client().unwrap().confirm,
        Some(Confirm::Unfriend(UserId::new(1002)))
    );
}

#[test]
fn contact_details_stay_hidden_until_asked_for() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("open-settings");
    let shown = |h: &Harness, wanted: &str| h.texts().iter().any(|text| text == wanted);
    assert!(shown(&h, "***@example.com"));
    assert!(!shown(&h, "you@example.com"));
    h.click("settings-reveal");
    assert!(shown(&h, "you@example.com"));
    h.click("close-settings");
    h.click("open-settings");
    assert!(!shown(&h, "you@example.com"));
}

#[test]
fn a_starred_gif_shows_up_under_favorites() {
    let mut h = in_general();
    h.click("gif-button");
    h.frames_until(|rt| rt.find("gif-trending").is_some());
    h.click("gif-trending");
    h.frames_until(|rt| rt.find("gif-star-1").is_some());
    h.click("gif-star-1");
    let saved = "/users/@me/settings-proto/2";
    h.frames_until(|rt| !posted(rt, "PATCH", saved).is_empty());
    assert!(posted(&h.rt, "POST", MESSAGES).is_empty());
    h.click("gif-back");
    h.click("gif-favorites");
    h.click("gif-0");
    assert_eq!(sent(&mut h)["content"], "https://example.com/gifs/2");
    assert!(posted(&h.rt, "POST", "/gifs/select").is_empty());
}

#[test]
fn categories_are_only_asked_for_once() {
    let mut h = in_general();
    for _ in 0..3 {
        h.click("gif-button");
        h.frames_until(|rt| rt.find("gif-trending").is_some());
        h.click("gif-button");
        assert!(h.rt.find("emoji-panel").is_none());
    }
    let requests = h.state().backend.replay.as_ref().unwrap().requests();
    let asked = requests
        .iter()
        .filter(|request| request.path.starts_with("/gifs/trending?"));
    assert_eq!(asked.count(), 1);
}

#[test]
fn an_emoji_name_turns_into_the_emoji() {
    let mut h = in_general();
    h.change(|state| state.composer_field().insert("nice :fire"));
    h.change(|state| state.composer_changed());
    h.change(|state| state.composer_field().insert(":"));
    h.change(|state| state.composer_changed());
    assert_eq!(h.state().client().unwrap().composer.text, "nice 🔥");
    h.change(|state| state.composer_field().insert(" :wave: :ferris:"));
    h.change(|state| state.send());
    assert_eq!(sent(&mut h)["content"], "nice 🔥 👋 <:ferris:7002>");
}
