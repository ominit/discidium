use discidium_audio::{AudioEvent, Progress, Recording as Recorded};

use super::*;

const MESSAGES: &str = "/channels/2101/messages";

fn with_sound(flags: u64) -> Harness {
    let mut h = in_general();
    let fake = h.state().backend.replay.as_ref().unwrap();
    let url = fake.store("song.ogg", b"OggS".to_vec());
    fake.dispatch(
        "MESSAGE_CREATE",
        json!({
            "id": "3200", "channel_id": "2101", "type": 0, "timestamp": "", "content": "",
            "author": {"id": "1001", "username": "ada"}, "flags": flags,
            "attachments": [{
                "id": "1", "filename": "song.ogg", "url": url, "size": 4,
                "content_type": "audio/ogg", "duration_secs": 65.0, "waveform": "AID/",
            }],
        }),
    );
    h.frames_until(|rt| rt.find("play-3200-0").is_some());
    h
}

fn hear(h: &mut Harness, event: AudioEvent) {
    h.change(|state| state.audio_event(event));
    h.rt.frame(0.0);
}

fn clock(h: &Harness) -> String {
    let shown = h.rt.elements().into_iter();
    shown
        .filter(|element| element.key.as_deref() == Some("clock-3200-0"))
        .find_map(|element| element.text)
        .unwrap()
}

fn is_playing(h: &Harness) -> bool {
    let now = h.state().listening.now.as_ref();
    now.is_some_and(|now| now.playing && !now.is_loading())
}

#[test]
fn a_voice_message_plays_pauses_and_starts_over() {
    let mut h = with_sound(8192);
    assert_eq!(clock(&h), "1:05");
    h.click("play-3200-0");
    h.frames_until(|rt| {
        rt.state
            .listening
            .now
            .as_ref()
            .is_some_and(|now| !now.is_loading())
    });
    assert!(is_playing(&h));
    hear(&mut h, AudioEvent::Playing(Progress::At(12.3)));
    assert_eq!(clock(&h), "0:12 / 1:05");
    h.click("speed-3200-0");
    assert!(h.texts().iter().any(|text| text == "1.5x"));
    h.click("play-3200-0");
    assert!(!is_playing(&h));
    hear(&mut h, AudioEvent::Playing(Progress::At(13.0)));
    assert_eq!(clock(&h), "0:12 / 1:05", "late news is ignored");
    h.click("play-3200-0");
    assert!(is_playing(&h));
    hear(&mut h, AudioEvent::Playing(Progress::End));
    assert!(!is_playing(&h));
    assert_eq!(clock(&h), "0:00 / 1:05");
}

#[test]
fn pressing_the_line_moves_there_and_leaving_stops() {
    let mut h = with_sound(0);
    h.click("position-3200-0");
    let at = h.state().listening.now.as_ref().unwrap().at;
    assert!((at - 32.5).abs() < 1.0, "{at}");
    h.click("play-3200-0");
    h.frames_until(|rt| {
        rt.state
            .listening
            .now
            .as_ref()
            .is_some_and(|now| !now.is_loading())
    });
    h.change(|state| state.select_channel(ChannelId::new(2102)));
    h.rt.frame(1.0 / 60.0);
    assert!(h.state().listening.now.is_none());
}

#[test]
fn a_file_that_does_not_play_says_why() {
    let mut h = with_sound(0);
    h.click("play-3200-0");
    hear(
        &mut h,
        AudioEvent::Playing(Progress::Failed("it is damaged".to_owned())),
    );
    assert!(h.rt.find("sound-problem-3200-0").is_some());
    assert!(!is_playing(&h));
}

fn recording() -> AudioEvent {
    AudioEvent::Recorded(Recorded {
        ogg: b"OggS".to_vec(),
        seconds: 1.5,
        waveform: vec![0, 255],
    })
}

#[test]
fn a_recorded_voice_message_is_sent_as_one() {
    let mut h = in_general();
    h.click("record-voice");
    assert!(h.rt.find("composer").is_none());
    let grew = AudioEvent::Recording {
        seconds: 1.5,
        level: 200,
    };
    hear(&mut h, grew);
    assert!(h.texts().iter().any(|text| text == "0:01"));
    h.click("send-recording");
    assert!(posted(&h.rt, "POST", MESSAGES).is_empty());
    hear(&mut h, recording());
    h.frames_until(|rt| !posted(rt, "POST", MESSAGES).is_empty());
    let sent = posted(&h.rt, "POST", MESSAGES).remove(0);
    assert_eq!(sent["flags"], 8192);
    assert_eq!(sent["attachments"][0]["duration_secs"], 1.5);
    assert!(h.state().client().unwrap().voice_note.is_none());
    h.frames_until(|rt| {
        let channel = rt.state.client().unwrap().snapshot.channel.as_ref();
        let last = channel.unwrap().messages.last().unwrap();
        last.is_voice() && !last.editable()
    });
    h.change(|state| state.composer_field().insert("words"));
    h.rt.frame(0.0);
    assert!(h.rt.find("record-voice").is_none());
}

#[test]
fn a_recording_waits_when_you_leave_and_escape_discards_it() {
    let mut h = in_general();
    h.click("record-voice");
    h.change(|state| state.select_channel(ChannelId::new(2102)));
    h.rt.frame(1.0 / 60.0);
    assert!(h.rt.find("voice-note").is_none());
    hear(&mut h, recording());
    assert!(posted(&h.rt, "POST", MESSAGES).is_empty());
    h.click("record-voice");
    assert!(h.state().client().unwrap().notice.is_some());

    h.change(|state| state.select_channel(ChannelId::new(2101)));
    h.rt.frame(0.0);
    assert!(h.texts().iter().any(|text| text == "Not sent yet"));
    h.change(State::escape);
    h.rt.frame(0.0);
    assert!(h.rt.find("voice-note").is_none());
    assert!(h.rt.find("composer").is_some());
}

#[test]
fn a_broken_microphone_ends_the_recording() {
    let mut h = in_general();
    h.click("record-voice");
    hear(
        &mut h,
        AudioEvent::InputFailed("no microphone found".to_owned()),
    );
    assert!(h.state().client().unwrap().voice_note.is_none());
    let notice = h.state().client().unwrap().notice.clone().unwrap();
    assert!(notice.contains("no microphone found"), "{notice}");
}

#[test]
fn a_voice_message_can_be_saved_and_turned_down() {
    let mut h = with_sound(8192);
    let folder = tempfile::tempdir().unwrap();
    let saved = folder.path().join("song.ogg");
    h.click("save-3200-0");
    h.rt.core_mut()
        .resolve_file_dialog(Some(saved.clone()))
        .unwrap();
    h.frames_until(|_| std::fs::read(&saved).is_ok_and(|bytes| bytes == b"OggS"));

    h.click("volume-3200-0");
    h.rt.frame(0.5);
    assert!(h.rt.find("file-volume-slider").is_some());
    h.change(|state| state.set_file_volume(30));
    let audio = h.state().settings.voice.audio(64_000, false, true);
    assert!((audio.file_volume - 0.3).abs() < 0.001);
    assert!(h.change(State::escape));
    h.rt.frame(0.5);
    assert!(h.rt.find("file-volume-slider").is_none());
}
