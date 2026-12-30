use discidium_core::model::UserId;
use discidium_core::voice::Status;
use discidium_core::{Feed, Refusal, StreamStage};

use super::*;
use crate::state::stage::Showing;

const ADA: UserId = UserId::new(1001);
const GRACE: UserId = UserId::new(1002);

fn stage(rt: &Runtime<State>) -> Option<StreamStage> {
    rt.state.watched().map(|stream| stream.stage)
}

fn in_call(rt: &Runtime<State>) -> bool {
    rt.state
        .call_here()
        .is_some_and(|call| call.status == Status::Connected)
}

fn in_server() -> Harness {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h
}

fn playing(rt: &Runtime<State>, feed: Feed) -> bool {
    let Some(scene) = rt.state.scene() else {
        return false;
    };
    let mut tiles = scene.focused.iter().chain(&scene.tiles);
    tiles.any(|tile| tile.feed == feed && tile.showing == Showing::Playing)
}

fn sent(h: &Harness, op: u8) -> Vec<serde_json::Value> {
    let sent = h.state().backend.replay.as_ref().unwrap().sent();
    sent.into_iter()
        .filter(|payload| payload["op"] == op)
        .collect()
}

#[test]
fn cameras_show_up_in_the_call() {
    let mut h = in_server();
    h.click("channel-2201");
    h.frames_until(|rt| playing(rt, Feed::Camera(ADA)));
    assert!(h.rt.find("tile-camera-1001").is_some());
    assert!(h.rt.find("tile-camera-1002").is_some());
    h.click("tile-camera-1001");
    let scene = h.state().scene().unwrap();
    assert_eq!(scene.focused.unwrap().feed, Feed::Camera(ADA));
    h.click("tile-camera-1001");
    assert!(h.state().scene().unwrap().focused.is_none());
    h.click("name-camera-1001");
    h.frames_until(|rt| rt.find("profile-volume").is_some());
    assert!(h.state().scene().unwrap().focused.is_none());
}

#[test]
fn watching_from_the_channel_list_joins_first() {
    let mut h = in_server();
    h.click("live-1002");
    h.frames_until(|rt| playing(rt, Feed::Stream(GRACE)) && in_call(rt));
    let scene = h.state().scene().unwrap();
    assert_eq!(scene.focused.unwrap().feed, Feed::Stream(GRACE));
    assert_eq!(scene.tiles.len(), 3, "you, Ada and Grace");
    assert!(h.rt.find("watching-strip").is_some());
    assert!(h.rt.find("watch-1002").is_none());
    h.click("stop-watching");
    assert_eq!(stage(&h.rt), None);
    h.frames_until(|rt| rt.find("watch-1002").is_some());
    h.frames_until(|_| true);
    assert_eq!(sent(&h, 20).len(), 1);
}

#[test]
fn full_screen_opens_and_escape_closes_it() {
    let mut h = in_server();
    h.click("live-1002");
    h.frames_until(|rt| playing(rt, Feed::Stream(GRACE)));
    h.click("full-screen-stream-1002");
    h.frames_until(|rt| rt.find("full-screen").is_some());
    h.change(|state| state.scroll_tile(Feed::Stream(GRACE), false));
    h.rt.frame(0.0);
    assert!(playing(&h.rt, Feed::Stream(GRACE)));
    h.press(Key::Escape, Mods::NONE);
    h.frames_until(|rt| rt.find("full-screen").is_none());
    assert!(playing(&h.rt, Feed::Stream(GRACE)));
}

#[test]
fn says_why_a_stream_cannot_be_watched_and_tries_again() {
    let mut h = in_server();
    let refuse = |h: &Harness, reason| {
        let replay = h.state().backend.replay.as_ref().unwrap();
        replay.refuse_streams(reason);
    };
    refuse(&h, Some("stream_full"));
    h.click("live-1002");
    h.frames_until(|rt| stage(rt) == Some(StreamStage::Refused(Refusal::Full)));
    h.frames_until(|rt| rt.find("stream-over").is_some());
    assert!(h.texts().iter().any(|text| text == "This stream is full."));
    assert!(h.rt.find("stop-watching").is_none());
    refuse(&h, None);
    h.click("watch-again");
    h.frames_until(|rt| playing(rt, Feed::Stream(GRACE)));
}

#[test]
fn a_finished_stream_says_so_and_closes() {
    let mut h = in_server();
    h.click("live-1002");
    h.frames_until(|rt| playing(rt, Feed::Stream(GRACE)));
    let replay = h.state().backend.replay.as_ref().unwrap();
    replay.dispatch(
        "STREAM_UPDATE",
        json!({"stream_key": "guild:2000:2201:1002", "paused": true}),
    );
    h.frames_until(|rt| rt.find("paused-stream-1002").is_some());
    let replay = h.state().backend.replay.as_ref().unwrap();
    replay.dispatch(
        "STREAM_DELETE",
        json!({"stream_key": "guild:2000:2201:1002", "reason": "stream_ended"}),
    );
    h.frames_until(|rt| rt.find("stream-over").is_some());
    let texts = h.texts();
    assert!(texts.iter().any(|text| text == "Grace stopped streaming."));
    assert!(h.rt.find("watch-again").is_none());
    h.click("close-stream");
    assert_eq!(stage(&h.rt), None);
    assert!(sent(&h, 19).is_empty(), "nothing left to stop");
}

#[test]
fn video_stops_when_it_is_not_on_screen() {
    let mut h = in_server();
    h.click("live-1002");
    h.frames_until(|rt| playing(rt, Feed::Stream(GRACE)));
    h.click("channel-2101");
    h.frames_until(|rt| rt.state.picture(Feed::Stream(GRACE)).is_none());
    assert!(h.state().picture(Feed::Camera(ADA)).is_none());
    assert_eq!(stage(&h.rt), Some(StreamStage::Live), "the sound goes on");
    assert!(h.rt.find("watching-strip").is_some());
    h.click("channel-2201");
    h.frames_until(|rt| playing(rt, Feed::Stream(GRACE)) && playing(rt, Feed::Camera(ADA)));
    h.change(|state| state.show_settings(Some(SettingsPage::Voice)));
    h.frames_until(|rt| rt.state.picture(Feed::Stream(GRACE)).is_none());
}

fn watching() -> Harness {
    let mut h = in_server();
    h.click("live-1002");
    h.frames_until(|rt| {
        in_call(rt)
            && rt.state.call_screen.since.is_some()
            && playing(rt, Feed::Stream(GRACE))
            && playing(rt, Feed::Camera(ADA))
    });
    h
}

fn minimize(h: &mut Harness) {
    h.rt.set_live_visible(false);
    h.frames_until(|rt| {
        rt.state.picture(Feed::Stream(GRACE)).is_none()
            && rt.state.picture(Feed::Camera(ADA)).is_none()
    });
}

#[test]
fn restoring_the_window_resumes_both_feeds_without_watching_again() {
    let mut h = watching();
    let since = h.state().call_screen.since;
    minimize(&mut h);
    assert!(in_call(&h.rt));
    assert_eq!(stage(&h.rt), Some(StreamStage::Live));
    assert!(!h.state().call_screen.is_awake());
    assert!(
        !h.rt.elements().iter().any(|element| {
            !element.exiting && element.role == "progressbar" && element.path.contains("tile-")
        }),
        "hidden video tiles should not animate loading spinners"
    );

    h.rt.set_live_visible(true);
    h.rt.frame(0.0);
    assert!(h.state().call_screen.is_awake());
    h.frames_until(|rt| playing(rt, Feed::Stream(GRACE)) && playing(rt, Feed::Camera(ADA)));
    assert_eq!(h.state().call_screen.since, since);
    assert_eq!(sent(&h, 20).len(), 1);
    assert!(sent(&h, 19).is_empty());
}

#[test]
fn disconnecting_while_minimized_closes_the_full_screen_call() {
    let mut h = watching();
    h.click("full-screen-stream-1002");
    h.frames_until(|rt| rt.find("full-screen").is_some());
    minimize(&mut h);
    assert!(h.state().is_full_screen());

    h.state().backend.replay.as_ref().unwrap().dispatch(
        "VOICE_STATE_UPDATE",
        json!({"guild_id": "2000", "channel_id": null, "user_id": "1000",
            "session_id": "demo-session"}),
    );
    h.frames_until(|rt| rt.state.client().unwrap().notice.is_some());
    assert!(h.state().call().is_none());
    assert!(h.state().call_screen.since.is_none());
    assert!(!h.state().is_full_screen());
    assert_eq!(stage(&h.rt), None);

    h.rt.set_live_visible(true);
    h.frames_until(|rt| rt.find("full-screen").is_none() && rt.find("gallery").is_none());
    assert!(h.state().picture(Feed::Stream(GRACE)).is_none());
    assert!(h.state().picture(Feed::Camera(ADA)).is_none());
}

#[test]
fn streams_have_their_own_volume() {
    let mut h = in_server();
    h.change(|state| {
        state.set_volume(GRACE, 50);
        state.set_stream_volume(GRACE, 20);
    });
    let audio = h.state().settings.voice.audio(64_000, false, true);
    assert!((audio.volumes[&GRACE] - 0.5).abs() < 0.001);
    assert!((audio.stream_volumes[&GRACE] - 0.2).abs() < 0.001);
    h.change(|state| state.set_stream_volume(GRACE, 100));
    assert!(h.state().settings.voice.stream_volumes.is_empty());
}

#[test]
fn leaving_the_call_closes_the_video() {
    let mut h = in_server();
    h.click("live-1002");
    h.frames_until(|rt| playing(rt, Feed::Stream(GRACE)));
    h.click("leave-call");
    h.frames_until(|rt| rt.state.scene().is_none());
    h.frames_until(|rt| rt.state.picture(Feed::Stream(GRACE)).is_none());
    assert!(h.rt.find("gallery").is_none());
}

fn area(h: &Harness, key: &str) -> Option<[f32; 4]> {
    let elements = h.rt.elements();
    let element = elements
        .iter()
        .find(|element| element.key.as_deref() == Some(key))?;
    let [x, y, width, height] = element.rect;
    Some([x, y, x + width, y + height])
}

#[test]
fn the_video_leaves_room_for_the_rest_of_the_call() {
    let mut h = in_server();
    h.click("live-1002");
    h.frames_until(|rt| playing(rt, Feed::Stream(GRACE)));
    for (width, height) in [(1200.0, 760.0), (720.0, 480.0)] {
        h.rt.set_viewport((width, height), 1.0);
        for _ in 0..2 {
            h.frames_until(|_| true);
            h.click("tile-stream-1002");
            h.rt.frame(1.0);
            h.rt.frame(1.0);
            let top = |key: &str| area(&h, key).unwrap();
            let [_, _, _, header] = top("stage-header");
            let [_, first, _, last] = top("gallery");
            let [_, bar, ..] = top("stage-controls");
            let [left, _, right, bottom] = top("stage");
            if let Some([start, _, end, _]) = area(&h, "tools-stream-1002") {
                assert!(left <= start && end <= right, "controls at {width}");
            }
            assert!(header <= first && last <= bar && bottom <= height);
            for tile in ["tile-stream-1002", "tile-camera-1001"] {
                if let Some([_, up, _, down]) = area(&h, tile) {
                    assert!(first <= up && down <= last + 1.0, "{tile} at {width}");
                }
            }
        }
    }
}
