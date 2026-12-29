use discidium_replay::Entry;

use super::servers::{fake, says};
use super::*;

const PINS: &str = "/channels/2101/messages/pins?limit=50";
const FORUM: &str = "/channels/2104/threads/search?archived=false&sort_by=last_message_time&sort_order=desc&limit=25&offset=0";

#[test]
fn home_waits_for_ready_before_showing_empty_lists() {
    let mut recording = Recording::demo();
    recording
        .entries
        .retain(|entry| !matches!(entry, Entry::GatewayReceived { payload } if payload["op"] == 0));
    let mut h = Harness::with(recording);
    h.frames_until(|rt| fake(&rt.state).sent().iter().any(|sent| sent["op"] == 2));
    assert!(h.rt.find("friends-loading").is_some());
    assert!(h.rt.find("conversations-loading").is_some());
    assert!(h.rt.find("friends-empty").is_none());
    assert!(!says(&h, "Conversations you start"));
    fake(h.state()).dispatch(
        "READY",
        json!({"user": {"id": "1000", "username": "you"}, "session_id": "new"}),
    );
    h.frames_until(connected);
    assert!(h.rt.find("friends-loading").is_none());
    assert!(h.rt.find("conversations-loading").is_none());
    assert!(h.rt.find("friends-empty").is_some());
    assert!(says(&h, "Conversations you start"));
}

fn failing_once(path: &str, success: serde_json::Value) -> Harness {
    let mut recording = Recording::demo();
    recording
        .entries
        .retain(|entry| !matches!(entry, Entry::Http { path: url, .. } if url == path));
    let mut h = Harness::with(recording);
    let fake = fake(h.state());
    fake.respond("GET", path, 503, json!({"message": "Unavailable"}));
    fake.respond("GET", path, 200, success);
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h
}

#[test]
fn pins_wait_for_an_explicit_retry_after_failure() {
    let mut h = failing_once(PINS, json!({"items": []}));
    h.click("pins-button");
    h.frames_until(|rt| rt.find("retry-pins").is_some());
    for _ in 0..5 {
        h.rt.frame(0.1);
    }
    assert!(!says(&h, "Nothing pinned"));
    assert_eq!(posted(&h.rt, "GET", PINS).len(), 1);
    let hold = fake(h.state()).hold_response("GET", PINS);
    h.click("retry-pins");
    h.frames_until(|rt| posted(rt, "GET", PINS).len() == 2);
    assert!(h.rt.find("retry-pins").is_none());
    assert!(h.rt.find("pins-empty").is_none());
    hold.send(()).unwrap();
    h.frames_until(|rt| rt.find("pins-empty").is_some());
    assert!(says(&h, "Nothing pinned"));
    assert_eq!(posted(&h.rt, "GET", PINS).len(), 2);
}

#[test]
fn a_pin_update_refreshes_once_and_keeps_the_previous_rows_on_failure() {
    let mut h = in_general();
    fake(h.state()).respond("GET", PINS, 503, json!({"message": "Unavailable"}));
    h.click("pins-button");
    h.frames_until(|rt| rt.find("pin-3003").is_some());
    fake(h.state()).dispatch("CHANNEL_PINS_UPDATE", json!({"channel_id": "2101"}));
    h.frames_until(|rt| {
        assert!(rt.find("pin-3003").is_some());
        rt.find("retry-pins").is_some()
    });
    assert_eq!(posted(&h.rt, "GET", PINS).len(), 2);
}

#[test]
fn a_failed_forum_is_not_an_empty_forum() {
    let mut h = failing_once(FORUM, json!({"threads": [], "has_more": false}));
    h.change(|s| s.select_channel(ChannelId::new(2104)));
    h.frames_until(|rt| rt.find("retry-forum").is_some());
    assert!(!says(&h, "No posts yet"));
    assert_eq!(posted(&h.rt, "GET", FORUM).len(), 1);
    h.click("retry-forum");
    h.frames_until(|rt| rt.find("forum-empty").is_some());
    assert!(says(&h, "No posts yet"));
    assert!(h.rt.find("retry-forum").is_none());
    assert_eq!(posted(&h.rt, "GET", FORUM).len(), 2);
}
