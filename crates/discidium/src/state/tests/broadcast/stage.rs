use super::*;
use crate::state::stage::Showing;

const ME: UserId = UserId::new(1000);
const GRACE: UserId = UserId::new(1002);

fn screen() -> FakeScreenCapture {
    display()
        .picker_kind(ScreenPickerKind::SystemOwned)
        .system_picker_choice("window:1")
}

#[test]
fn an_unconfirmed_screen_has_a_preview_but_no_live_badge() {
    let screen = screen();
    let _guard = screen.install();
    let mut h = voice::in_lounge();
    h.state()
        .backend
        .replay
        .as_ref()
        .unwrap()
        .refuse_streams(Some("rtc_server_failed"));
    h.click("share-screen");
    h.frames_until(|rt| rt.find("capture-start").is_some());
    h.change(|state| {
        state.start_sharing();
        let scene = state.scene().unwrap();
        let tile = scene
            .tiles
            .iter()
            .find(|tile| tile.feed == Feed::Stream(ME))
            .unwrap();
        assert!(state.picture(tile.feed).is_some());
        assert!(!tile.live);
    });
    h.frames_until(|rt| !rt.state.broadcast.active(Kind::Screen));
    assert_eq!(screen.active_count(), 0);
}

#[test]
fn my_screen_is_on_stage_without_a_voice_state_echo() {
    let screen = screen();
    let _guard = screen.install();
    let mut h = voice::in_lounge();
    h.click("share-screen");
    h.frames_until(|rt| rt.find("capture-start").is_some());
    assert!(h.state().picture(Feed::Stream(ME)).is_none());
    h.change(|state| {
        let client = state.client_mut().unwrap();
        for channel in &mut client.snapshot.channels {
            channel.voice.retain(|user| user.id != ME);
        }
        state.start_sharing();
        let scene = state.scene().unwrap();
        let tile = scene
            .tiles
            .iter()
            .find(|tile| tile.feed == Feed::Stream(ME))
            .unwrap();
        assert_eq!(tile.showing, Showing::Playing);
        assert!(state.picture(tile.feed).is_some());
    });
    h.frames_until(|rt| {
        rt.state.scene().is_some_and(|scene| {
            scene
                .tiles
                .iter()
                .any(|tile| tile.feed == Feed::Stream(ME) && tile.live)
        })
    });
    assert!(h.rt.find("watch-1000").is_none());
    h.click("tile-stream-1000");
    assert_eq!(
        h.state().scene().unwrap().focused.unwrap().feed,
        Feed::Stream(ME)
    );
    assert!(h.rt.find("stop-watching").is_none());
    assert!(h.rt.find("stream-volume-line").is_none());
    h.click("full-screen-stream-1000");
    h.frames_until(|rt| rt.find("full-screen").is_some());
    h.click("stage-screen");
    h.frames_until(|rt| rt.find("full-screen").is_none());
    assert!(h.rt.find("tile-stream-1000").is_none());
    assert!(h.state().viewer.focused.is_none());
    assert!(h.state().picture(Feed::Stream(ME)).is_none());
    assert_eq!(screen.active_count(), 0);
    assert_eq!(outgoing(&h, 20), 0);
}

#[test]
fn local_screen_camera_and_watched_stream_are_independent() {
    let screen = screen();
    let _screen = screen.install();
    let camera = camera();
    let _camera = camera.install();
    let mut h = voice::in_lounge();
    h.click("share-camera");
    h.click("capture-source-0");
    h.click("capture-start");
    h.click("watch-1002");
    h.frames_until(|rt| rt.state.picture(Feed::Stream(GRACE)).is_some());
    h.click("share-screen");
    h.frames_until(|rt| rt.find("capture-start").is_some());
    h.click("capture-start");
    let scene = h.state().scene().unwrap();
    assert_eq!(scene.focused.unwrap().feed, Feed::Stream(GRACE));
    for feed in [Feed::Camera(ME), Feed::Stream(ME)] {
        assert!(
            scene
                .tiles
                .iter()
                .any(|tile| tile.feed == feed && tile.showing == Showing::Playing)
        );
        assert!(h.state().picture(feed).is_some());
    }
    h.click("full-screen-stream-1000");
    h.frames_until(|rt| {
        let replay = rt.state.backend.replay.as_ref().unwrap();
        replay
            .stream_voice()
            .wants(ME.get())
            .as_object()
            .is_some_and(|wants| wants.values().any(|value| value == 0))
    });
    assert!(h.state().is_watching(GRACE));
    assert!(h.rt.find("stop-watching").is_none());
    assert!(h.rt.find("stream-volume-line").is_none());
    h.change(State::stop_watching);
    h.rt.frame(0.0);
    assert!(h.state().is_full_screen());
    assert_eq!(
        h.state().scene().unwrap().focused.unwrap().feed,
        Feed::Stream(ME)
    );
    assert!(h.state().picture(Feed::Stream(ME)).is_some());
    assert_eq!(outgoing(&h, 20), 1);
    h.click("stage-screen");
    assert!(h.state().picture(Feed::Stream(ME)).is_none());
    assert!(h.state().picture(Feed::Camera(ME)).is_some());
    assert_eq!(camera.active_count(), 1);
}
