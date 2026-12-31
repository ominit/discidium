use super::*;
use discidium_video::{FrameRate, Quality, Resolution};
use rune::{Pixels, ScreenTarget};

pub(in crate::state::tests) fn sources() -> FakeScreenCapture {
    let mut fake = FakeScreenCapture::new().picker_kind(ScreenPickerKind::InApp);
    for (index, name) in [
        "Main display",
        "Second display",
        "Drawing board",
        "Project notes",
        "Timeline",
    ]
    .into_iter()
    .enumerate()
    {
        let id = format!("source:{index}");
        let kind = if index < 2 {
            ScreenSourceKind::Display
        } else {
            ScreenSourceKind::Window
        };
        fake = fake.source(ScreenSourceInfo::new(
            &id,
            kind,
            name,
            (index >= 2).then(|| "Studio".to_owned()),
            [1920, 1080],
        ));
        if index != 1 {
            let color = [
                [68, 107, 176, 255],
                [0, 0, 0, 255],
                [36, 99, 100, 255],
                [93, 63, 146, 255],
                [145, 74, 60, 255],
            ][index];
            fake = fake.thumbnail(&id, Pixels::from_rgba(16, 9, color.repeat(16 * 9)));
        }
    }
    fake
}

#[test]
fn the_picker_groups_sources_and_only_captures_the_selected_one() {
    let fake = sources();
    for index in 5..14 {
        let id = format!("source:{index}");
        fake.add_source(ScreenSourceInfo::new(
            &id,
            ScreenSourceKind::Window,
            format!("Document {index}"),
            None,
            [800, 600],
        ));
        fake.set_thumbnail(id, Pixels::from_rgba(1, 1, vec![255; 4]));
    }
    let _guard = fake.install();
    let mut h = voice::in_lounge();
    h.rt.set_viewport((720.0, 480.0), 1.0);
    h.click("share-screen");
    h.frames_until(|rt| rt.find("capture-thumbnail-0").is_some());
    assert!(fake.started_configs().is_empty());
    assert!(h.rt.find("capture-thumbnail-1").is_none());
    let [x, y, w, _] = area(&h, "capture-source-0").unwrap();
    let [other, top, ..] = area(&h, "capture-source-1").unwrap();
    assert_eq!(y, top);
    assert!(other >= x + w);
    assert!(h.rt.find("capture-thumbnail-13").is_none());
    let [_, top, _, height] = area(&h, "capture-picker").unwrap();
    assert!(top >= 0.0 && top + height <= 480.0);
    let (left, down) = h.place("capture-content");
    h.rt.wheel(left, down, -600.0);
    h.frames_until(|rt| rt.find("capture-thumbnail-13").is_some());
    h.rt.frame(0.5);
    assert!(fake.started_configs().is_empty());
    assert!(h.rt.elements().iter().any(|item| {
        item.path.contains("capture-source-13/")
            && item.text.as_deref() == Some("Timeline")
            && item.visible[3] > 0.0
    }));
    h.click("capture-source-13");
    h.frames_until(|rt| rt.find("capture-start").is_some());
    assert_eq!(fake.started_configs().len(), 1);
    assert_eq!(
        fake.started_configs()[0].0,
        ScreenTarget::Source("source:4".to_owned())
    );
    assert!(h.texts().contains(&"Timeline".to_owned()));
    assert!(h.rt.find("capture-window-icon").is_some());
    assert_eq!(outgoing(&h, 18), 0);
    h.click("capture-30 FPS");
    h.click("capture-back");
    h.frames_until(|rt| rt.find("capture-source-0").is_some());
    assert_eq!(fake.active_count(), 0);
    assert_eq!(
        h.state()
            .broadcast
            .chooser
            .as_ref()
            .unwrap()
            .quality
            .frame_rate,
        FrameRate::Fps30
    );
}

#[test]
fn quality_controls_work_in_the_shortest_window_before_going_live() {
    let fake = display()
        .picker_kind(ScreenPickerKind::SystemOwned)
        .system_picker_choice("window:1");
    let _guard = fake.install();
    let mut h = voice::in_lounge();
    h.rt.set_viewport((720.0, 480.0), 1.0);
    h.click("share-screen");
    h.frames_until(|rt| rt.find("capture-start").is_some());
    h.rt.frame(0.5);
    let quality = |h: &Harness| h.state().broadcast.chooser.as_ref().unwrap().quality;
    assert_eq!(quality(&h), Quality::default());
    assert!(h.rt.find("capture-60 FPS").is_none());
    assert!(h.rt.find("capture-1080p").is_none());
    for key in [
        "capture-480p",
        "capture-720p",
        "capture-15 FPS",
        "capture-30 FPS",
        "capture-start",
    ] {
        let [x, y, w, height] = area(&h, key).unwrap();
        assert!(
            x >= 0.0 && x + w <= 720.0 && y >= 0.0 && y + height <= 480.0,
            "{key}"
        );
    }
    h.click("capture-480p");
    h.click("capture-30 FPS");
    assert_eq!(
        quality(&h),
        Quality {
            resolution: Resolution::P480,
            frame_rate: FrameRate::Fps30
        }
    );
    assert_eq!(outgoing(&h, 18), 0);
    assert_eq!(fake.started_configs().len(), 1);
    assert!(fake.started_configs()[0].1.fps >= 30);
    h.click("capture-start");
    h.frames_until(|rt| rt.state.broadcast.active(Kind::Screen));
    assert_eq!(fake.active_count(), 1);
}

#[test]
fn capture_buttons_fit_next_to_the_call_name() {
    let mut h = voice::in_lounge();
    h.change(|s| s.change_settings(|settings| settings.sidebar_width = 180));
    h.rt.frame(0.5);
    let [left, top, width, height] = area(&h, "call-line").unwrap();
    let [start, _, name, _] = area(&h, "call-place").unwrap();
    assert!(name >= 32.0);
    let mut end = start + name;
    for key in [
        "share-camera",
        "share-screen",
        "toggle-noise-suppression",
        "leave-call",
    ] {
        let [x, y, w, h] = area(&h, key).unwrap();
        assert!(
            x >= end && x + w <= left + width && y >= top && y + h <= top + height,
            "{key}"
        );
        end = x + w;
    }
}

fn update_plan(h: &mut Harness, plan: u8) {
    let mut me =
        serde_json::to_value(h.state().client().unwrap().session.cache().me().unwrap()).unwrap();
    me["premium_type"] = json!(plan);
    h.state()
        .backend
        .replay
        .as_ref()
        .unwrap()
        .dispatch("USER_UPDATE", me);
    h.frames_until(|rt| {
        rt.state
            .client()
            .unwrap()
            .session
            .cache()
            .me()
            .unwrap()
            .premium_type
            == Some(plan)
    });
}

pub(in crate::state::tests) fn nitro_call() -> Harness {
    let mut h = voice::in_lounge();
    update_plan(&mut h, 2);
    h
}

#[test]
fn nitro_video_choices_are_reachable_without_restarting_capture() {
    let fake = sources();
    let _guard = fake.install();
    let mut h = nitro_call();
    h.rt.set_viewport((720.0, 480.0), 1.0);
    h.click("share-screen");
    h.frames_until(|rt| rt.find("capture-source-0").is_some());
    h.click("capture-source-0");
    h.frames_until(|rt| rt.find("capture-start").is_some());
    assert!(h.texts().contains(&"Main display".to_owned()));
    assert!(h.rt.find("capture-display-icon").is_some());
    for (width, height) in [(320, 180), (90, 160)] {
        fake.push_test_frame(width, height).unwrap();
        h.frames_until(|rt| {
            rt.elements().iter().any(|element| {
                let [_, _, w, h] = element.rect;
                element.key.as_deref() == Some("capture-preview")
                    && (w / h - width as f32 / height as f32).abs() < 0.02
            })
        });
    }
    for (label, resolution) in [
        ("1080p", Resolution::P1080),
        ("Source", Resolution::Source),
        ("1440p", Resolution::P1440),
    ] {
        h.click(&format!("capture-{label}"));
        assert_eq!(
            h.state()
                .broadcast
                .chooser
                .as_ref()
                .unwrap()
                .quality
                .resolution,
            resolution
        );
    }
    h.click("capture-60 FPS");
    assert_eq!(
        h.state()
            .broadcast
            .chooser
            .as_ref()
            .unwrap()
            .quality
            .frame_rate,
        FrameRate::Fps60
    );
    assert_eq!(fake.started_configs().len(), 1);
    assert_eq!(fake.started_configs()[0].1.fps, 60);
    update_plan(&mut h, 3);
    h.click("capture-start");
    assert_eq!(outgoing(&h, 18), 0);
    assert!(!h.state().broadcast.active(Kind::Screen));
    assert_eq!(fake.active_count(), 0);
    assert!(
        h.texts()
            .iter()
            .any(|text| text.contains("no longer available"))
    );
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn choosing_stream_audio_never_changes_call_playback() {
    use rune::media::AudioOutputDevice;

    let fake = display()
        .picker_kind(ScreenPickerKind::SystemOwned)
        .system_picker_choice("window:1");
    let _guard = fake.install();
    let mut h = voice::in_lounge();
    h.rt.set_viewport((720.0, 480.0), 1.0);
    let call_output = h.state().settings.voice.output.clone();
    let call_volume = h.state().settings.voice.output_volume;
    h.click("share-screen");
    h.frames_until(|rt| rt.find("capture-start").is_some());
    assert!(h.rt.find("share-mode-off").is_some());
    h.change(|s| {
        s.edit_stream_audio(|outputs| {
            outputs.devices.push(AudioOutputDevice::new(
                "games",
                "Game sound",
                true,
                2,
                48000,
            ))
        });
    });
    h.click("share-mode-device");
    assert!(h.rt.find("share-mode-include").is_some());
    h.click("share-mode-off");
    assert!(h.rt.find("share-output-0").is_none());
    h.click("share-mode-device");
    h.click("share-output-0");
    assert!(h.texts().contains(&"Game sound".to_owned()));
    assert!(h.rt.find("share-app-self").is_none());
    let output = h
        .state()
        .broadcast
        .chooser
        .as_ref()
        .unwrap()
        .outputs
        .device
        .as_ref()
        .unwrap();
    assert_eq!(output.id(), "games");
    assert_eq!(h.state().settings.voice.output, call_output);
    assert_eq!(h.state().settings.voice.output_volume, call_volume);
    assert_eq!(outgoing(&h, 18), 0);
    h.click("capture-start");
    assert!(h.state().broadcast.sharing_audio());
}

pub(in crate::state::tests) fn audio_list(h: &mut Harness) {
    use crate::stream_audio::App;
    h.change(|s| {
        s.edit_stream_audio(|outputs| {
            outputs.apps = [
                (10, "Block Game"),
                (20, "Music"),
                (30, "Web browser"),
                (40, "Video editor"),
            ]
            .into_iter()
            .map(|(pid, name)| App {
                pid,
                name: name.to_owned(),
            })
            .collect();
        })
    });
}

#[test]
fn stream_audio_is_inline_with_quality_and_only_selected_requires_an_app() {
    use crate::state::broadcast::AudioMode;
    let fake = sources();
    let _guard = fake.install();
    let mut h = voice::in_lounge();
    h.rt.set_viewport((720.0, 480.0), 1.0);
    h.click("share-screen");
    h.frames_until(|rt| rt.find("capture-source-2").is_some());
    h.click("capture-source-2");
    h.frames_until(|rt| rt.find("capture-start").is_some());
    let mode = |h: &Harness| h.state().broadcast.chooser.as_ref().unwrap().outputs.mode;
    let selected = |h: &Harness| {
        h.state()
            .broadcast
            .chooser
            .as_ref()
            .unwrap()
            .outputs
            .selected
            .iter()
            .map(|app| app.pid)
            .collect::<Vec<_>>()
    };
    assert_eq!(mode(&h), AudioMode::Off);
    audio_list(&mut h);
    h.click("share-mode-include");
    h.click("capture-start");
    assert_eq!(mode(&h), AudioMode::Include);
    assert_eq!(outgoing(&h, 18), 0);
    let self_y = area(&h, "share-app-self").unwrap()[1];
    assert!(area(&h, "share-app-10").unwrap()[1] < self_y);
    assert!(self_y < area(&h, "share-app-20").unwrap()[1]);
    assert!(h.rt.elements().iter().any(|item| {
        item.key.as_deref() == Some("share-app-self") && item.path.contains("share-audio-list/")
    }));
    let ready = |h: &Harness| h.state().broadcast.chooser.as_ref().unwrap().audio_ready();
    h.click("share-app-self");
    assert!(ready(&h));
    assert!(selected(&h).is_empty());
    h.click("share-app-self");
    assert!(!ready(&h));
    h.click("share-app-10");
    h.click("share-app-30");
    assert_eq!(selected(&h), [10, 30]);
    let muted = |h: &Harness| h.texts().iter().filter(|label| *label == "Muted").count();
    assert_eq!(muted(&h), 3);
    h.click("share-app-self");
    assert_eq!(muted(&h), 2);
    assert_eq!(selected(&h), [10, 30]);
    h.click("capture-480p");
    assert_eq!(selected(&h), [10, 30]);
    h.click("share-mode-exclude");
    assert!(selected(&h).is_empty());
    h.click("share-app-20");
    assert_eq!(mode(&h), AudioMode::Exclude);
    assert_eq!(selected(&h), [20]);
    assert_eq!(muted(&h), 2);
    h.click("share-app-self");
    assert_eq!(muted(&h), 1);
    assert_eq!(selected(&h), [20]);
    let [x, y, w, height] = area(&h, "capture-preview").unwrap();
    let [audio_x, audio_y, ..] = area(&h, "share-audio").unwrap();
    let width = area(&h, "share-mode-off").unwrap()[2];
    let device = (!cfg!(target_os = "macos")).then_some("share-mode-device");
    for mode in ["share-mode-include", "share-mode-exclude"]
        .into_iter()
        .chain(device)
    {
        assert!((area(&h, mode).unwrap()[2] - width).abs() <= 1.0);
    }
    assert!(audio_x >= x + w && audio_y < y + height);
    for key in [
        "capture-480p",
        "capture-720p",
        "capture-15 FPS",
        "capture-30 FPS",
    ] {
        let [left, top, width, ..] = area(&h, key).unwrap();
        assert!(top >= y + height && left + width <= audio_x, "{key}");
    }
    for key in [
        "capture-preview",
        "capture-480p",
        "share-app-40",
        "share-app-self",
        "capture-start",
    ] {
        let [x, y, w, height] = area(&h, key).unwrap();
        assert!(
            x >= 0.0 && x + w <= 720.0 && y >= 0.0 && y + height <= 480.0,
            "{key}"
        );
    }
    h.click("share-mode-off");
    assert_eq!(mode(&h), AudioMode::Off);
    h.click("capture-start");
    assert!(!h.state().broadcast.sharing_audio());
}

#[test]
fn window_audio_defaults_to_its_owner_but_never_to_us_or_the_whole_output() {
    use crate::state::broadcast::AudioMode;
    use crate::stream_audio::App;
    let fake = sources();
    let _guard = fake.install();
    let mut h = voice::in_lounge();
    let owner = App {
        pid: std::process::id() + 1,
        name: "Studio".to_owned(),
    };
    let me = App {
        pid: std::process::id(),
        name: "Discidium".to_owned(),
    };
    for (result, expected) in [
        (Some(owner.clone()), Some(owner)),
        (Some(me), None),
        (None, None),
    ] {
        h.click("share-screen");
        h.frames_until(|rt| rt.find("capture-source-2").is_some());
        h.click("capture-source-2");
        h.frames_until(|rt| rt.find("capture-start").is_some());
        let (send, receive) = std::sync::mpsc::channel();
        h.change(|s| s.broadcast.chooser.as_mut().unwrap().window_audio = Some(receive));
        h.rt.frame(0.5);
        assert!(h.rt.find("share-audio").is_none());
        send.send(result.map(|app| (app, None))).unwrap();
        h.frames_until(|rt| rt.find("share-audio").is_some());
        let outputs = &h.state().broadcast.chooser.as_ref().unwrap().outputs;
        assert_eq!(outputs.selected, expected.as_slice());
        assert_eq!(
            outputs.mode,
            if expected.is_some() {
                AudioMode::Include
            } else {
                AudioMode::Off
            }
        );
        h.click("capture-close");
    }
}
