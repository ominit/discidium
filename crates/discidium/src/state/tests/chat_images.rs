use super::*;
use crate::markdown::Emoji;

const GENERAL: ChannelId = ChannelId::new(2101);
const HELP: ChannelId = ChannelId::new(2102);

fn wants(h: &Harness, emoji: u64) -> bool {
    h.state().images.is_expected(&Emoji::url_for(emoji, false))
}

fn help_has(rt: &Runtime<State>, message: u64) -> bool {
    let client = rt.state.client().unwrap();
    let cache = client.session.cache();
    cache
        .messages(HELP)
        .is_some_and(|help| help.get(MessageId::new(message)).is_some())
}

fn with_an_unseen_emoji_in_help() -> Harness {
    let mut h = Harness::with_pictures();
    h.frames_until(connected);
    h.click("guild-2000");
    h.frames_until(|rt| rt.find("msg-3005").is_some());
    h.change(|state| state.select_channel(HELP));
    h.frames_until(|rt| rt.find("msg-3203").is_some());
    h.change(|state| state.select_channel(GENERAL));
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "MESSAGE_CREATE",
        json!({
            "id": "3900", "channel_id": "2102", "type": 0, "timestamp": "",
            "content": "<:wave:501>", "author": {"id": "1000", "username": "you"},
        }),
    );
    h.frames_until(|rt| help_has(rt, 3900));
    for _ in 0..30 {
        h.rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!wants(&h, 501));
    h
}

#[test]
fn opening_a_cached_channel_asks_for_its_pictures_at_once() {
    let mut h = with_an_unseen_emoji_in_help();
    h.change(|state| state.select_channel(HELP));
    h.rt.frame(0.0);
    assert!(wants(&h, 501));
}

#[test]
fn warming_a_channel_loads_its_pictures_without_opening_it() {
    let mut h = with_an_unseen_emoji_in_help();
    h.change(|state| state.warm_chat_images(HELP));
    assert!(wants(&h, 501));
    let url = Emoji::url_for(501, false);
    h.frames_until(|rt| rt.state.images.is_loaded(&url));
    assert_eq!(h.state().client().unwrap().channel, Some(GENERAL));
}

#[test]
fn a_mentioned_face_is_ready_when_a_warmed_channel_opens() {
    let mut h = with_an_unseen_emoji_in_help();
    let mo = json!({"id": "7001", "username": "mo", "avatar": "face-7001"});
    let fake = h.state().backend.replay.as_ref().unwrap();
    fake.dispatch(
        "RELATIONSHIP_ADD",
        json!({"id": "7001", "type": 1, "user": mo}),
    );
    fake.dispatch(
        "MESSAGE_CREATE",
        json!({
            "id": "3901", "channel_id": "2102", "type": 0, "timestamp": "",
            "content": "<@7001>", "author": {"id": "1000", "username": "you"},
            "mentions": [mo],
        }),
    );
    h.frames_until(|rt| help_has(rt, 3901));
    let user: discidium_core::model::User = serde_json::from_value(mo).unwrap();
    let url = user.avatar_url(crate::snapshot::AVATAR_SIZE).unwrap();
    h.change(|state| state.warm_chat_images(HELP));
    h.frames_until(|rt| rt.state.images.is_loaded(&url));
    h.state().images.get(&url).unwrap().wait().unwrap();
    for _ in 0..30 {
        h.rt.frame(1.0 / 60.0);
    }
    assert!(h.state().images.face(&url).is_none());
    h.change(|state| state.select_channel(HELP));
    h.rt.frame(0.0);
    assert!(h.state().images.face(&url).is_some());
}

fn long_ago() -> Instant {
    Instant::now().checked_sub(Duration::from_secs(10)).unwrap()
}

#[test]
fn a_picture_that_failed_while_warming_loads_once_its_channel_opens() {
    let mut h = with_an_unseen_emoji_in_help();
    let url = Emoji::url_for(501, false);
    h.change(|state| {
        state.images.expect(&url, crate::images::EMOJI_PT);
        state.images.fail_at(&url, long_ago());
    });
    h.rt.frame(0.0);
    assert!(!wants(&h, 501));
    h.change(|state| state.select_channel(HELP));
    h.frames_until(|rt| rt.state.images.is_loaded(&url));
}

#[test]
fn a_picture_that_fails_in_the_open_channel_is_fetched_again() {
    let mut h = with_an_unseen_emoji_in_help();
    let url = Emoji::url_for(501, false);
    h.change(|state| {
        state.images.expect(&url, crate::images::EMOJI_PT);
        state.select_channel(HELP);
    });
    h.frames_until(|rt| rt.find("msg-3900").is_some());
    assert!(!h.state().images.is_loaded(&url));
    h.change(|state| state.images.fail_at(&url, long_ago()));
    h.frames_until(|rt| rt.state.images.is_loaded(&url));
}
