mod edit;
mod stage;

pub(super) mod chooser;

use super::*;
use crate::state::broadcast::Kind;
use discidium_core::Feed;
use discidium_core::model::UserId;
use rune::{
    CameraDevice, CameraPosition, FakeCamera, FakeScreenCapture, MediaPermission, ScreenPickerKind,
    ScreenSourceInfo, ScreenSourceKind,
};

fn camera() -> FakeCamera {
    FakeCamera::new().device(CameraDevice::new(
        "front",
        "Front camera",
        true,
        CameraPosition::Front,
    ))
}

pub(super) fn display() -> FakeScreenCapture {
    FakeScreenCapture::new().source(ScreenSourceInfo::new(
        "window:1",
        ScreenSourceKind::Window,
        "Drawing board",
        None,
        [320, 180],
    ))
}

fn outgoing(h: &Harness, op: u64) -> usize {
    h.state()
        .backend
        .replay
        .as_ref()
        .unwrap()
        .sent()
        .iter()
        .filter(|msg| msg["op"] == op)
        .count()
}

#[test]
fn camera_preview_is_local_until_confirmed_and_shutdown_stops_the_device() {
    let fake = camera();
    let _guard = fake.install();
    let mut h = voice::in_lounge();
    let before = outgoing(&h, 4);
    h.click_call_button("share-camera");
    h.click("capture-source-0");
    h.frames_until(|rt| rt.find("capture-preview").is_some());
    assert_eq!(fake.active_count(), 1);
    assert_eq!(outgoing(&h, 4), before);
    assert!(!h.state().broadcast.active(Kind::Camera));
    h.click("capture-close");
    assert_eq!(fake.active_count(), 0);
    h.click_call_button("share-camera");
    h.click("capture-source-0");
    h.click("capture-start");
    assert!(h.state().broadcast.active(Kind::Camera), "{:?}", h.texts());
    assert!(h.state().picture(Feed::Camera(UserId::new(1000))).is_some());
    h.frames_until(|rt| {
        voice::voice_states(rt)
            .last()
            .is_some_and(|d| d["self_video"] == true)
    });
    h.frames_until(|rt| {
        rt.state
            .call_here()
            .is_some_and(|call| call.privacy_code.is_some())
    });
    let mut next = std::time::Instant::now();
    h.frames_until(|rt| {
        let now = std::time::Instant::now();
        if now >= next {
            assert_eq!(fake.push_test_frame(64, 48).unwrap(), 1);
            next = now + Duration::from_millis(66);
        }
        let server = rt.state.backend.replay.as_ref().unwrap().call_voice();
        let video = server.video_state(1000);
        let size = &video["streams"][0]["max_resolution"];
        size["width"] == 64 && size["height"] == 48 && server.video_frames(1000) >= 2
    });
    h.click("leave-call");
    assert_eq!(fake.active_count(), 0);
    assert!(!h.state().broadcast.active(Kind::Camera));
}

#[test]
fn a_window_preview_never_broadcasts_on_escape_or_call_exit() {
    let fake = display().picker_kind(ScreenPickerKind::InApp);
    let _guard = fake.install();
    let mut h = voice::in_lounge();
    h.rt.set_viewport((720.0, 480.0), 1.0);
    h.click_call_button("share-screen");
    h.frames_until(|rt| rt.find("capture-source-0").is_some());
    assert!(h.texts().contains(&"Drawing board".to_owned()));
    h.click("capture-source-0");
    h.frames_until(|rt| rt.find("capture-start").is_some());
    assert_eq!(fake.active_count(), 1);
    assert!(h.texts().contains(&"Drawing board".to_owned()));
    let [_, y, _, height] = area(&h, "capture-start").unwrap();
    assert!(
        y >= 0.0 && y + height <= 480.0,
        "start {y} + {height}, dialog {:?}, body {:?}",
        area(&h, "capture-setup"),
        area(&h, "capture-content")
    );
    assert_eq!(
        h.state().broadcast.chooser.as_ref().unwrap().outputs.mode,
        crate::state::broadcast::AudioMode::Off
    );
    h.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    h.rt.frame(0.0);
    assert_eq!(fake.active_count(), 0);
    assert_eq!(outgoing(&h, 18), 0);
}

#[test]
fn the_desktop_picker_only_starts_streaming_on_go_live() {
    let fake = display()
        .picker_kind(ScreenPickerKind::SystemOwned)
        .system_picker_choice("window:1");
    let _guard = fake.install();
    let mut h = voice::in_lounge();
    h.click_call_button("share-screen");
    h.frames_until(|rt| rt.find("capture-start").is_some());
    assert_eq!(outgoing(&h, 18), 0);
    h.click("capture-start");
    h.frames_until(|rt| {
        rt.state
            .backend
            .replay
            .as_ref()
            .unwrap()
            .sent()
            .iter()
            .any(|msg| msg["op"] == 18)
    });
    h.frames_until(|rt| {
        rt.state
            .backend
            .replay
            .as_ref()
            .unwrap()
            .publishing_voice()
            .is_some_and(|voice| voice.video_frames(1000) > 0)
    });
    assert!(h.state().broadcast.active(Kind::Screen));
    h.click_call_button("share-screen");
    assert_eq!(fake.active_count(), 0);
    assert!(!h.state().broadcast.active(Kind::Screen));
    h.frames_until(|rt| {
        rt.state
            .backend
            .replay
            .as_ref()
            .unwrap()
            .sent()
            .iter()
            .any(|msg| msg["op"] == 19)
    });
}

#[test]
fn a_gateway_disconnect_closes_the_camera_and_any_pending_preview() {
    let camera = camera();
    let _camera = camera.install();
    let display = display().picker_kind(ScreenPickerKind::InApp);
    let _display = display.install();
    let mut h = voice::in_lounge();
    h.click_call_button("share-camera");
    h.click("capture-source-0");
    h.click("capture-start");
    assert!(h.state().broadcast.active(Kind::Camera));
    h.click_call_button("share-screen");
    h.frames_until(|rt| rt.find("capture-source-0").is_some());
    h.click("capture-source-0");
    h.frames_until(|rt| rt.find("capture-preview").is_some());
    assert_eq!(camera.active_count(), 1);
    assert_eq!(display.active_count(), 1);
    h.state().backend.replay.as_ref().unwrap().disconnect(4000);
    h.frames_until(|rt| rt.state.broadcast.chooser.is_none());
    assert_eq!(camera.active_count(), 0);
    assert_eq!(display.active_count(), 0);
    assert!(!h.state().broadcast.active(Kind::Camera));
    assert_eq!(outgoing(&h, 18), 0);
    assert!(h.state().call_here().is_some());
}

#[test]
fn a_denied_camera_does_not_start_video() {
    let fake = camera()
        .permission(MediaPermission::Denied)
        .answers(MediaPermission::Denied);
    let _guard = fake.install();
    let mut h = voice::in_lounge();
    h.click_call_button("share-camera");
    h.frames_until(|rt| rt.find("capture-back").is_some());
    assert!(h.rt.find("capture-start").is_none());
    assert_eq!(fake.active_count(), 0);
    assert!(!h.state().broadcast.active(Kind::Camera));
}

#[test]
fn all_call_controls_fit_on_a_narrow_stage() {
    let mut h = voice::in_lounge();
    h.rt.set_viewport((720.0, 480.0), 1.0);
    h.rt.frame(0.5);
    h.point_at("stage");
    h.rt.frame(0.25);
    let [left, _, width, _] = area(&h, "stage").unwrap();
    let mut edge = left;
    for key in [
        "stage-invite",
        "stage-microphone",
        "stage-choose-microphone",
        "stage-headphones",
        "stage-choose-speakers",
        "stage-camera",
        "stage-screen",
        "stage-leave",
        "stage-full-screen",
    ] {
        let [x, _, w, _] = area(&h, key).unwrap_or_else(|| panic!("missing {key}"));
        assert!(
            w > 0.0 && edge <= x && x + w <= left + width,
            "{key} at {x} with width {w} outside {edge}..{}",
            left + width
        );
        edge = x + w;
    }
}

#[test]
fn sharing_a_display_warns_before_opening_the_camera() {
    let screen = display().picker_kind(ScreenPickerKind::InApp);
    let _screen = screen.install();
    let camera = camera();
    let _camera = camera.install();
    let mut h = voice::in_lounge();
    h.click_call_button("share-screen");
    h.frames_until(|rt| rt.find("capture-source-0").is_some());
    h.click("capture-source-0");
    h.click("capture-start");
    h.frames_until(|rt| rt.state.broadcast.active(Kind::Screen));
    h.click_call_button("share-camera");
    assert!(h.rt.find("capture-confirm").is_some());
    assert!(h.rt.find("capture-source-0").is_none());
    h.click("capture-cancel");
    assert_eq!(camera.active_count(), 0);
    assert_eq!(screen.active_count(), 1);
    h.click_call_button("share-camera");
    h.click("capture-confirm");
    h.click("capture-source-0");
    h.frames_until(|rt| rt.find("capture-preview").is_some());
    assert_eq!(camera.active_count(), 1);
    assert!(!h.state().broadcast.active(Kind::Camera));
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn sharing_system_audio_disables_microphone_playback_until_stopped() {
    let screen = display().picker_kind(ScreenPickerKind::InApp);
    let _guard = screen.install();
    let mut h = voice::in_lounge();
    h.click_call_button("share-screen");
    h.frames_until(|rt| rt.find("capture-source-0").is_some());
    h.click("capture-source-0");
    h.click("share-mode-device");
    h.click("share-output-default");
    h.click("capture-start");
    assert!(h.state().broadcast.sharing_audio());
    h.change(|s| s.show_settings(Some(SettingsPage::Voice)));
    h.rt.frame(0.0);
    assert!(
        h.texts()
            .iter()
            .any(|text| text.contains("Stop sharing system audio"))
    );
    h.change(State::test_microphone);
    assert!(!h.state().voice.testing);
    h.change(|s| s.toggle_capture(Kind::Screen));
    h.change(State::test_microphone);
    assert!(h.state().voice.testing);
}

#[test]
fn a_microphone_test_cannot_be_sent_as_system_audio() {
    let screen = display().picker_kind(ScreenPickerKind::InApp);
    let _guard = screen.install();
    let mut h = voice::in_lounge();
    h.click_call_button("share-screen");
    h.frames_until(|rt| rt.find("capture-source-0").is_some());
    h.click("capture-source-0");
    h.frames_until(|rt| rt.find("capture-start").is_some());
    h.change(|s| {
        s.test_microphone();
        assert!(s.voice.testing);
        s.broadcast.chooser.as_mut().unwrap().outputs.mode =
            crate::state::broadcast::AudioMode::Device;
        s.start_sharing();
    });
    assert_eq!(screen.active_count(), 0);
    assert!(
        h.state()
            .client()
            .unwrap()
            .notice
            .as_deref()
            .unwrap()
            .contains("microphone test")
    );
    assert_eq!(outgoing(&h, 18), 0);
}
