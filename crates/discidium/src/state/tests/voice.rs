use discidium_audio::AudioEvent;
use discidium_core::model::UserId;
use discidium_core::voice::Status;

use super::*;

const LOUNGE: ChannelId = ChannelId::new(2201);

pub(super) fn in_lounge() -> Harness {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.click("channel-2201");
    h.frames_until(|rt| {
        rt.state
            .call_here()
            .is_some_and(|call| call.status == Status::Connected)
    });
    h.rt.frame(0.0);
    h
}

pub(super) fn voice_states(rt: &Runtime<State>) -> Vec<serde_json::Value> {
    let sent = rt.state.backend.replay.as_ref().unwrap().sent();
    sent.into_iter()
        .filter(|payload| payload["op"] == 4)
        .map(|payload| payload["d"].clone())
        .collect()
}

#[test]
fn clicking_a_voice_channel_joins_it() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    let says = |h: &Harness, wanted: &str| h.texts().iter().any(|text| text == wanted);
    h.state().backend.replay.as_ref().unwrap().hold_joins();
    h.click("channel-2201");
    h.frames_until(|rt| voice_states(rt).len() == 1);
    assert!(says(&h, "Connecting"));
    h.state().backend.replay.as_ref().unwrap().release_joins();
    h.frames_until(|rt| {
        let call = rt.state.call_here();
        call.is_some_and(|call| call.status == Status::Connected)
    });
    h.rt.frame(0.0);
    assert!(!says(&h, "Connecting"));
    assert_eq!(h.state().client().unwrap().channel, Some(LOUNGE));

    assert!(h.texts().iter().any(|text| text == "Lounge / Rust Corner"));
    h.frames_until(|rt| rt.find("tile-camera-1000").is_some());
    assert!(h.rt.find("tile-camera-1002").is_some());
    h.click("channel-2201");
    h.click("leave-call");
    h.frames_until(|rt| rt.find("tile-camera-1000").is_none());
    assert!(h.rt.find("call-strip").is_none());
    assert!(h.rt.find("join-voice").is_some());
    h.frames_until(|rt| voice_states(rt).len() == 2);
    let channels: Vec<_> = voice_states(&h.rt)
        .iter()
        .map(|state| state["channel_id"].clone())
        .collect();
    assert_eq!(channels, [json!("2201"), json!(null)]);
}

fn update_arrives(h: &mut Harness) {
    let update = Inbox::Client {
        session: h.state().client().unwrap().session.id(),
        event: discidium_core::ClientEvent::CallChanged,
    };
    h.state().inbox_tx.send(update).unwrap();
    h.rt.frame(0.0);
}

#[test]
fn a_press_counts_when_a_line_goes_away_in_the_same_frame() {
    let mut h = in_lounge();
    h.change(|state| state.voice.problem = Some("Your microphone isn't working".to_owned()));
    let (x, y) = h.point_at("leave-call");
    h.rt.pointer_down(x, y);
    h.rt.pointer_up(x, y);
    h.rt.state.voice.problem = None;
    update_arrives(&mut h);
    assert!(h.state().call_here().is_none());
}

#[test]
fn a_press_counts_when_the_voice_panel_opens_in_the_same_frame() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    let (x, y) = h.point_at("toggle-microphone");
    h.rt.pointer_down(x, y);
    h.rt.pointer_up(x, y);
    h.rt.state.join_voice(LOUNGE);
    update_arrives(&mut h);
    assert!(h.rt.find("call-strip").is_some());
    assert!(h.state().settings.voice.muted);
}

#[test]
fn the_chat_button_opens_the_channel_without_joining() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("guild-2000");
    h.click("chat-2201");
    h.frames_until(|rt| rt.state.client().unwrap().channel == Some(LOUNGE));
    assert!(h.rt.find("chat-panel").is_some());
    assert!(h.state().call().is_none());
    assert!(voice_states(&h.rt).is_empty());
}

#[test]
fn muting_and_deafening_tell_the_call() {
    let mut h = in_lounge();
    h.click("toggle-microphone");
    h.click("toggle-headphones");
    h.click("toggle-microphone");
    h.frames_until(|rt| voice_states(rt).len() == 4);
    let states: Vec<_> = voice_states(&h.rt)
        .iter()
        .map(|state| (state["self_mute"] == true, state["self_deaf"] == true))
        .collect();
    assert_eq!(
        states,
        [(false, false), (true, false), (true, true), (false, false)]
    );
}

#[test]
fn being_kicked_ends_the_call_and_says_so() {
    let mut h = in_lounge();
    h.state().backend.replay.as_ref().unwrap().dispatch(
        "VOICE_STATE_UPDATE",
        json!({"guild_id": "2000", "channel_id": null, "user_id": "1000",
            "session_id": "demo-session"}),
    );
    h.frames_until(|rt| rt.find("notice").is_some());
    assert!(h.state().call().is_none());
    assert!(h.rt.find("call-strip").is_none());
}

#[test]
fn each_audio_device_clears_only_its_own_warning() {
    let mut h = Harness::demo();
    h.change(|state| {
        state.audio_event(AudioEvent::OutputFailed("unplugged".to_owned()));
        let output = state.voice.problem.clone().unwrap();
        state.audio_event(AudioEvent::InputFailed("missing".to_owned()));
        let input = state.voice.problem.clone().unwrap();
        assert!(input.contains("missing"));
        assert!(output.contains("unplugged"));

        state.audio_event(AudioEvent::InputRecovered);
        assert_eq!(state.voice.problem.as_ref(), Some(&output));
        state.audio_event(AudioEvent::InputFailed("missing".to_owned()));
        state.audio_event(AudioEvent::OutputRecovered);
        assert_eq!(state.voice.problem.as_ref(), Some(&input));
        state.audio_event(AudioEvent::InputRecovered);
        assert!(state.voice.problem.is_none());
    });
}

#[test]
fn shows_who_is_talking() {
    let mut h = in_lounge();
    let talk = |on| AudioEvent::Talking {
        user: Some(UserId::new(1001)),
        on,
    };
    h.change(|state| state.audio_event(talk(true)));
    h.change(|state| {
        state.audio_event(AudioEvent::Talking {
            user: None,
            on: true,
        })
    });
    let talking = h.state().voice.talking.iter().copied();
    assert_eq!(
        talking.collect::<Vec<_>>(),
        [UserId::new(1000), UserId::new(1001)]
    );
    h.change(|state| state.audio_event(talk(false)));
    assert_eq!(h.state().voice.talking.len(), 1);
}

#[test]
fn each_person_has_their_own_volume() {
    let mut h = in_lounge();
    h.click("name-camera-1002");
    h.frames_until(|rt| rt.find("profile-volume").is_some());
    h.click("profile-volume");
    let volume = h.state().volume_of(UserId::new(1002));
    assert_eq!(volume, 100);
    h.change(|state| state.set_volume(UserId::new(1002), 40));
    let audio = h.state().settings.voice.audio(64_000, false, true);
    assert!((audio.volumes[&UserId::new(1002)] - 0.4).abs() < 0.001);
    assert!(h.rt.find("profile-volume").is_some());
}

#[test]
fn voice_settings_can_be_changed() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("open-settings");
    h.click("settings-voice");
    let (x, y) = h.rt.find("output-volume").unwrap();
    h.rt.pointer_down(x + 60.0, y);
    h.rt.pointer_up(x + 60.0, y);
    h.rt.frame(0.0);
    let volume = h.state().settings.voice.output_volume;
    assert!((150..=180).contains(&volume), "{volume}");
    h.click("automatic-sensitivity");
    assert_eq!(h.state().settings.voice.sensitivity, Some(-50));
    h.frames_until(|rt| rt.find("sensitivity").is_some());
}

#[test]
fn quitting_during_a_call_says_goodbye_first() {
    let mut h = in_lounge();
    h.change(|state| state.quit());
    assert_eq!(
        h.change(|state| state.goodbyes.try_recv()),
        Err(tokio::sync::mpsc::error::TryRecvError::Disconnected)
    );
}

#[test]
fn volume_sliders_fit_the_narrowest_window() {
    let mut h = Harness::demo();
    h.frames_until(connected);
    h.click("open-settings");
    h.click("settings-voice");
    for key in ["input-volume", "output-volume"] {
        let [_, _, width, _] = area(&h, key).unwrap();
        assert!((width - 200.0).abs() < 0.5, "{width}");
    }

    h.rt.set_viewport((720.0, 480.0), 1.0);
    h.rt.frame(1.0);
    let elements = h.rt.elements();
    let page = area(&h, "settings-page").unwrap();
    let amounts: Vec<_> = elements
        .iter()
        .filter(|element| element.text.as_deref() == Some("100%"))
        .collect();
    assert_eq!(amounts.len(), 2);
    for amount in amounts {
        let [x, _, width, _] = amount.rect;
        assert!(x + width <= page[0] + page[2] - 24.0, "{:?}", amount.rect);
    }

    let [x, y, width, height] = area(&h, "output-volume").unwrap();
    assert!((100.0..200.0).contains(&width), "{width}");
    let y = y + height / 2.0;
    for (share, wanted) in [(1.0, 200), (0.5, 100), (0.0, 0)] {
        let at = x + 1.0 + (width - 2.0) * share;
        h.rt.pointer_down(at, y);
        h.rt.pointer_up(at, y);
        h.rt.frame(0.0);
        assert_eq!(h.state().settings.voice.output_volume, wanted);
        h.rt.frame(1.0);
        let elements = h.rt.elements();
        let knob = elements
            .iter()
            .find(|element| {
                element.path.contains("/output-volume/")
                    && element.fill == rune::Color::WHITE
                    && !element.exiting
            })
            .unwrap()
            .rect;
        let [left, top, size, height] = knob;
        assert_eq!([size, height], [14.0, 14.0]);
        assert!((top + height / 2.0 - y).abs() < 1.0);
        let expected = x + (width - size) * share;
        assert!(
            (left - expected).abs() < 0.5,
            "at {wanted}%: {knob:?}, expected x={expected}"
        );
    }
}
