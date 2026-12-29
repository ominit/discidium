use rune::{GlobalShortcutEvent, ShortcutId, ShortcutPhase};

use super::*;

fn event(h: &mut Harness, id: u32, phase: ShortcutPhase) {
    h.change(|state| {
        state.talk_event(GlobalShortcutEvent {
            id: ShortcutId(id),
            phase,
        })
    });
    h.rt.frame(0.0);
}

fn enabled() -> Harness {
    let mut h = voice::in_lounge();
    h.change(|s| {
        s.change_settings(|settings| settings.voice.push_to_talk = true);
        s.talk.registered = Some(ShortcutId(7));
        s.talk.requested = Some(s.settings.voice.talk_key.clone());
    });
    h.rt.frame(0.5);
    h
}

#[test]
fn talk_works_in_the_background_without_toggling_discord_mute() {
    let mut h = enabled();
    let before = voice::voice_states(&h.rt);
    assert_eq!(h.state().audio_settings().push_to_talk, Some(false));
    h.change(|s| s.window_focus(false));
    event(&mut h, 7, ShortcutPhase::Pressed);
    assert_eq!(h.state().audio_settings().push_to_talk, Some(true));
    event(&mut h, 7, ShortcutPhase::Released);
    assert_eq!(h.state().audio_settings().push_to_talk, Some(false));
    assert_eq!(before, voice::voice_states(&h.rt));
}

#[test]
fn muting_or_leaving_requires_a_new_press_and_old_keys_cannot_open_the_mic() {
    let mut h = enabled();
    event(&mut h, 6, ShortcutPhase::Pressed);
    assert!(!h.state().talk.held());
    event(&mut h, 7, ShortcutPhase::Pressed);
    h.change(State::toggle_microphone);
    assert!(!h.state().talk.held());
    event(&mut h, 7, ShortcutPhase::Pressed);
    h.change(State::toggle_microphone);
    assert!(!h.state().talk.held());
    h.change(|s| s.change_settings(|settings| settings.voice.talk_key = "f9".to_owned()));
    event(&mut h, 7, ShortcutPhase::Pressed);
    assert!(!h.state().talk.held());
    h.change(|s| s.push_to_talk(true));
    assert!(h.state().talk.held());
    h.change(State::leave_voice);
    assert!(!h.state().talk.held());
}

#[test]
fn the_call_strip_has_a_hold_button_when_global_shortcuts_are_unavailable() {
    let mut h = enabled();
    h.change(|s| s.talk.problem = Some("Not available".to_owned()));
    let (x, y) = h.point_at("talk-hold");
    assert!(h.texts().contains(&"Hold here to talk".to_owned()));
    h.rt.pointer_down(x, y);
    h.rt.frame(0.0);
    assert!(h.state().talk.held());
    h.change(|s| s.window_focus(false));
    assert!(!h.state().talk.held());
    h.rt.pointer_up(500.0, 200.0);
    h.rt.frame(0.0);
    assert!(!h.state().talk.held());
}

#[test]
fn voice_settings_capture_a_shortcut_and_restore_sensitivity_when_disabled() {
    let mut h = in_general();
    h.click("open-settings");
    h.click("settings-voice");
    h.click("push-to-talk");
    assert!(h.state().settings.voice.push_to_talk);
    assert!(h.rt.find("automatic-sensitivity").is_none());
    h.click("talk-key");
    h.rt.key(KeyEvent {
        key: Key::Function(9),
        mods: Mods::default(),
    });
    h.rt.frame(0.0);
    assert_eq!(h.state().settings.voice.talk_key, "f9");
    h.click("push-to-talk");
    assert_eq!(h.state().audio_settings().push_to_talk, None);
    assert!(h.rt.find("automatic-sensitivity").is_some());
}

#[test]
fn full_screen_keeps_the_hold_button_and_call_warnings_visible() {
    let mut h = enabled();
    h.rt.set_viewport((720.0, 480.0), 1.0);
    h.change(|s| s.talk.problem = Some("Not available".to_owned()));
    h.rt.frame(0.5);
    h.point_at("stage");
    h.rt.frame(0.25);
    h.click("stage-full-screen");
    h.change(|s| s.client_mut().unwrap().notice = Some("Capture stopped".to_owned()));
    h.rt.frame(0.5);
    assert!(h.rt.find("notice").is_some());
    let (x, y) = h.point_at("talk-hold");
    h.rt.pointer_down(x, y);
    h.rt.frame(0.0);
    assert!(h.state().talk.held());
    h.change(State::toggle_full_screen);
    assert!(!h.state().talk.held());
    h.rt.pointer_up(x, y);
}
