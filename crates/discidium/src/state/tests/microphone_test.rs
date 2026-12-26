use discidium_audio::AudioEvent;
use discidium_core::voice::Status;

use super::voice::{in_lounge, voice_states};
use super::*;

const LOUNGE: ChannelId = ChannelId::new(2201);
const OPEN: (bool, bool) = (false, false);
const MUTED: (bool, bool) = (true, false);
const SILENT: (bool, bool) = (true, true);

fn silences(h: &Harness) -> Vec<(bool, bool)> {
    voice_states(&h.rt)
        .iter()
        .map(|state| (state["self_mute"] == true, state["self_deaf"] == true))
        .collect()
}

fn told(h: &mut Harness, wanted: &[(bool, bool)]) {
    h.frames_until(|rt| voice_states(rt).len() >= wanted.len());
    for _ in 0..5 {
        h.rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(silences(h), wanted);
}

fn start_test(h: &mut Harness) {
    h.change(|state| state.show_settings(Some(SettingsPage::Voice)));
    h.rt.frame(0.0);
    h.change(State::test_microphone);
    h.rt.frame(0.0);
    assert!(h.state().voice.testing);
}

fn connected_to_a_call(h: &mut Harness) {
    h.frames_until(|rt| {
        rt.state
            .call_here()
            .is_some_and(|call| call.status == Status::Connected)
    });
}

#[test]
fn a_test_silences_the_call_and_then_restores_it() {
    let mut h = in_lounge();
    let before = h.state().settings.clone();
    start_test(&mut h);
    told(&mut h, &[OPEN, SILENT]);
    assert_eq!(h.state().settings, before);
    h.change(State::test_microphone);
    told(&mut h, &[OPEN, SILENT, OPEN]);
    assert_eq!(h.state().settings, before);
}

#[test]
fn closing_the_settings_ends_the_test() {
    let mut h = in_lounge();
    h.click("toggle-microphone");
    start_test(&mut h);
    told(&mut h, &[OPEN, MUTED, SILENT]);
    h.change(|state| state.show_settings(None));
    h.rt.frame(0.0);
    assert!(!h.state().voice.testing);
    told(&mut h, &[OPEN, MUTED, SILENT, MUTED]);
}

#[test]
fn a_test_changes_nothing_for_someone_already_deafened() {
    let mut h = in_lounge();
    h.click("toggle-headphones");
    start_test(&mut h);
    h.change(State::test_microphone);
    told(&mut h, &[OPEN, SILENT]);
    assert!(h.state().settings.voice.deafened);
}

#[test]
fn muting_during_a_test_counts_once_it_ends() {
    let mut h = in_lounge();
    start_test(&mut h);
    h.change(State::toggle_microphone);
    told(&mut h, &[OPEN, SILENT]);
    h.change(State::test_microphone);
    told(&mut h, &[OPEN, SILENT, MUTED]);
}

#[test]
fn leaving_the_call_ends_the_test() {
    let mut h = in_lounge();
    start_test(&mut h);
    told(&mut h, &[OPEN, SILENT]);
    h.change(State::leave_voice);
    assert!(!h.state().voice.testing);
    told(&mut h, &[OPEN, SILENT, OPEN]);
    assert_eq!(voice_states(&h.rt)[2]["channel_id"], json!(null));
    h.change(|state| state.join_voice(LOUNGE));
    connected_to_a_call(&mut h);
    told(&mut h, &[OPEN, SILENT, OPEN, OPEN]);
}

#[test]
fn losing_the_call_ends_the_test() {
    let mut h = in_lounge();
    start_test(&mut h);
    told(&mut h, &[OPEN, SILENT]);
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "VOICE_STATE_UPDATE",
        json!({"guild_id": "2000", "channel_id": null, "user_id": "1000",
            "session_id": "demo-session"}),
    );
    h.frames_until(|rt| rt.state.call().is_none() && !rt.state.voice.testing);
    told(&mut h, &[OPEN, SILENT]);
    assert!(!h.state().settings.voice.muted && !h.state().settings.voice.deafened);
}

#[test]
fn joining_a_call_ends_the_test_and_joins_unmuted() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    start_test(&mut h);
    assert!(voice_states(&h.rt).is_empty());
    h.change(|state| state.enter_voice(LOUNGE));
    assert!(!h.state().voice.testing);
    connected_to_a_call(&mut h);
    told(&mut h, &[OPEN]);
}

#[test]
fn moving_to_another_account_ends_the_test() {
    let mut h = in_lounge();
    start_test(&mut h);
    told(&mut h, &[OPEN, SILENT]);
    h.change(State::add_account);
    h.rt.frame(0.0);
    assert!(!h.state().voice.testing);
    assert!(h.state().call().is_some());
    told(&mut h, &[OPEN, SILENT, OPEN]);
}

#[test]
fn the_meter_says_what_the_call_hears() {
    let mut h = in_lounge();
    let silenced = |rt: &mut Runtime<State>| rt.find("microphone-test-silence").is_some();
    h.change(|state| state.show_settings(Some(SettingsPage::Voice)));
    h.rt.frame(0.0);
    assert!(!silenced(&mut h.rt));
    let level = AudioEvent::Level {
        decibels: -30.0,
        would_send: true,
    };
    h.change(|state| state.audio_event(level.clone()));
    assert_eq!(h.state().voice.level, None, "late news is ignored");
    start_test(&mut h);
    h.change(|state| state.audio_event(level));
    h.rt.frame(0.0);
    assert!(silenced(&mut h.rt));
    assert!(h.state().voice.would_send);
    h.click("microphone-test");
    h.frames_until(|rt| !silenced(rt));
    assert_eq!(h.state().voice.level, None);
}
