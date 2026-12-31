use super::*;
use crate::state::broadcast::AudioMode;
use discidium_video::{FrameRate, Quality, Resolution};

fn settings(h: &Harness) -> &crate::state::broadcast::Chooser {
    h.state().broadcast.chooser.as_ref().unwrap()
}

fn published(rt: &Runtime<State>, fps: u32) -> bool {
    rt.state
        .backend
        .replay
        .as_ref()
        .unwrap()
        .publishing_voice()
        .is_some_and(|voice| {
            voice.video_frames(1000) > 0
                && voice.video_state(1000)["streams"][0]["max_framerate"] == fps
        })
}

fn start() -> Harness {
    let mut h = voice::in_lounge();
    h.rt.set_viewport((720.0, 480.0), 1.0);
    h.click_call_button("share-screen");
    h.frames_until(|rt| rt.find("capture-source-0").is_some());
    h.click("capture-source-0");
    h.frames_until(|rt| rt.find("capture-cursor").is_some());
    h.click("capture-start");
    h.frames_until(|rt| published(rt, 15));
    h
}

#[test]
fn cancelling_stream_edits_releases_only_the_new_preview() {
    let screen = chooser::sources();
    let _guard = screen.install();
    let mut h = start();
    h.point_at("stage");
    h.rt.frame(0.25);
    let [x, _, width, _] = area(&h, "stage").unwrap();
    let mut edge = x;
    for key in [
        "stage-screen",
        "stage-settings",
        "stage-leave",
        "stage-full-screen",
    ] {
        let [left, _, w, _] = area(&h, key).unwrap();
        assert!(
            left >= edge && left + w <= x + width,
            "{key} at {left} + {w} outside {edge}..{}",
            x + width
        );
        edge = left + w;
    }
    h.click("stage-settings");
    assert!(settings(&h).editing);
    assert_eq!(screen.started_configs().len(), 1);
    h.click("capture-30 FPS");
    h.click("capture-cursor");
    assert!(!settings(&h).show_cursor);
    assert_eq!(screen.active_count(), 2);
    assert!(!screen.started_configs().last().unwrap().1.show_cursor);
    h.press(Key::Escape, Mods::NONE);
    assert_eq!(screen.active_count(), 1);
    assert!(published(&h.rt, 15));
    h.click_call_button("share-settings");
    assert!(settings(&h).show_cursor);
    assert_eq!(settings(&h).quality, Quality::default());
    h.click("capture-back");
    h.frames_until(|rt| rt.find("capture-source-1").is_some());
    h.click("capture-source-1");
    h.frames_until(|rt| rt.find("capture-cursor").is_some());
    h.click("capture-close");
    assert!(h.state().broadcast.active(Kind::Screen));
    assert_eq!(screen.active_count(), 1);
    assert_eq!(outgoing(&h, 18), 1);
    assert_eq!(outgoing(&h, 19), 0);
}

#[test]
fn changing_quality_audio_and_source_keeps_the_same_stream() {
    let screen = chooser::sources();
    let _guard = screen.install();
    let mut h = start();
    h.click_call_button("share-settings");
    h.click("capture-back");
    h.frames_until(|rt| rt.find("capture-source-1").is_some());
    h.click("capture-source-1");
    h.frames_until(|rt| rt.find("capture-cursor").is_some());
    h.click("capture-480p");
    h.click("capture-30 FPS");
    h.click("share-mode-exclude");
    h.click("capture-cursor");
    assert_eq!(screen.active_count(), 2);
    let [left, top, w, height] = area(&h, "capture-cursor").unwrap();
    let [x, y, label_width, label_height] = area(&h, "capture-label").unwrap();
    let [icon, _, _, _] = area(&h, "capture-display-icon").unwrap();
    assert!(left >= x + label_width && left + w <= 720.0);
    assert!((left + w - icon - 300.0).abs() <= 1.0);
    assert!((top + height / 2.0 - y - label_height / 2.0).abs() <= 1.0);
    h.click("capture-start");
    h.frames_until(|rt| published(rt, 30));
    assert!(h.state().broadcast.sharing_audio());
    assert_eq!(screen.active_count(), 1);
    h.click_call_button("share-settings");
    assert_eq!(
        settings(&h).quality,
        Quality {
            resolution: Resolution::P480,
            frame_rate: FrameRate::Fps30,
        }
    );
    assert_eq!(settings(&h).outputs.mode, AudioMode::Exclude);
    assert!(!settings(&h).show_cursor);
    assert!(h.texts().contains(&"Second display".to_owned()));
    let configs = screen.started_configs();
    h.click("share-mode-off");
    h.click("capture-start");
    assert!(!h.state().broadcast.sharing_audio());
    assert_eq!(screen.started_configs(), configs);
    assert_eq!(outgoing(&h, 18), 1);
    assert_eq!(outgoing(&h, 19), 0);
    h.click_call_button("share-screen");
    assert_eq!(screen.active_count(), 0);
}

#[test]
fn cursor_choice_reopens_the_desktop_picker_before_broadcasting() {
    let screen = display()
        .picker_kind(ScreenPickerKind::SystemOwned)
        .system_picker_choice("window:1");
    let _guard = screen.install();
    let mut h = voice::in_lounge();
    h.click_call_button("share-screen");
    h.frames_until(|rt| rt.find("capture-cursor").is_some());
    h.click("capture-cursor");
    h.frames_until(|rt| rt.find("capture-start").is_some());
    let configs = screen.started_configs();
    assert_eq!(configs.len(), 2);
    assert!(configs[0].1.show_cursor);
    assert!(!configs[1].1.show_cursor);
    assert_eq!(configs[1].0, rune::ScreenTarget::SystemPicker);
    assert_eq!(screen.active_count(), 1);
    assert_eq!(outgoing(&h, 18), 0);
    h.click("capture-start");
    h.frames_until(|rt| published(rt, 15));
    h.click_call_button("share-settings");
    assert!(!settings(&h).show_cursor);
    h.change(|s| s.toggle_capture(Kind::Screen));
    assert!(h.state().broadcast.chooser.is_none());
    assert_eq!(screen.active_count(), 0);
}
