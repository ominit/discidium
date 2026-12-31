use super::*;
use crate::state::broadcast::Kind;

const CONTROLS: f32 = 38.0;

fn narrow(mut h: Harness, width: u16) -> Harness {
    h.change(|s| {
        s.change_settings(|settings| {
            settings.sidebar_width = width;
            settings.game_button = true;
        });
    });
    rest(&mut h);
    h
}

fn rest(h: &mut Harness) {
    h.rt.pointer_move(700.0, 200.0);
    h.rt.frame(0.5);
    h.rt.frame(0.5);
}

fn center([left, _, width, _]: [f32; 4]) -> f32 {
    left + width / 2.0
}

#[track_caller]
fn same(a: f32, b: f32) {
    assert!((a - b).abs() <= 0.5, "{a} is not {b}");
}

#[test]
fn resting_anywhere_on_the_call_slides_it_up_over_its_controls() {
    let mut h = narrow(voice::in_lounge(), 180);
    let [_, line, ..] = area(&h, "call-line").unwrap();
    let account = area(&h, "panel-line").unwrap();
    same(area(&h, "call-controls").unwrap()[3], 0.0);
    for key in ["leave-call", "call-place", "call-signal"] {
        h.point_at(key);
        h.rt.frame(0.05);
        same(area(&h, "call-line").unwrap()[1], line);
        h.rt.frame(0.5);
        h.rt.frame(0.5);
        same(area(&h, "call-line").unwrap()[1], line - CONTROLS);
        assert_eq!(area(&h, "panel-line").unwrap(), account);
        rest(&mut h);
        same(area(&h, "call-line").unwrap()[1], line);
    }
}

#[test]
fn a_call_shows_only_live_buttons_until_hovered() {
    let screen = broadcast::chooser::sources();
    let _guard = screen.install();
    let mut h = narrow(voice::in_lounge(), 180);
    assert!(h.rt.find("call-live").is_none());
    h.click_call_button("share-screen");
    h.frames_until(|rt| rt.find("capture-source-0").is_some());
    h.click("capture-source-0");
    h.frames_until(|rt| rt.find("capture-start").is_some());
    h.click("capture-start");
    h.frames_until(|rt| rt.state.broadcast.active(Kind::Screen));
    rest(&mut h);
    assert!(h.rt.find("live-camera").is_none());
    let [name, _, width, _] = area(&h, "call-place").unwrap();
    let [live, ..] = area(&h, "live-screen").unwrap();
    assert!(width >= 32.0 && name + width <= live);

    h.point_at("call-line");
    h.rt.frame(0.5);
    h.rt.frame(0.5);
    assert!(h.rt.find("live-screen").is_none());
    let buttons = ["share-camera", "share-screen", "toggle-noise-suppression"]
        .map(|key| area(&h, key).unwrap());
    for button in buttons {
        same(button[2], buttons[0][2]);
    }
    let icon =
        h.rt.elements()
            .into_iter()
            .find(|element| element.path.contains("share-screen/"))
            .unwrap();
    same(center(icon.rect), center(buttons[1]));
    let [settings, _, width, _] = area(&h, "share-settings").unwrap();
    same(settings + width, buttons[1][0] + buttons[1][2]);

    h.click("share-screen");
    h.frames_until(|rt| !rt.state.broadcast.active(Kind::Screen));
}

#[test]
fn your_name_shows_at_every_width_and_is_cut_off_only_when_it_is_too_long() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    let long = "Robin of the very long display name";
    for (name, width, cut) in [
        ("You", 180, false),
        ("You", 248, false),
        (long, 180, true),
        (long, 248, true),
    ] {
        h = narrow(h, width);
        h.change(move |s| {
            s.client_mut().unwrap().snapshot.me.as_mut().unwrap().name = name.to_owned();
        });
        h.rt.frame(0.5);
        let shown =
            h.rt.elements()
                .into_iter()
                .find(|element| {
                    element.path.contains("status-picker/") && element.text.as_deref() == Some(name)
                })
                .unwrap();
        assert_eq!(shown.text_cut, cut, "{name} at {width}");
        assert!(shown.rect[2] >= 20.0, "{name} at {width}");
        let picker = area(&h, "status-picker").unwrap();
        let mut edge = picker[0] + picker[2];
        let tools = [
            "game-activity",
            "toggle-microphone",
            "toggle-headphones",
            "open-settings",
        ]
        .map(|key| area(&h, key).unwrap());
        for tool in tools {
            assert!(tool[0] >= edge, "{name} at {width}");
            edge = tool[0] + tool[2];
        }
        for pair in tools.windows(2) {
            same(pair[1][0] - pair[0][0], 34.0);
        }
    }
}
