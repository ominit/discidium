use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use super::sounds::voice;
use super::*;

fn push(held: bool) -> Settings {
    Settings {
        push_to_talk: Some(held),
        ..Settings::default()
    }
}

fn call(settings: Settings) -> (Worker, UnboundedReceiver<Frame>) {
    let (frames, sent) = unbounded_channel();
    let mut worker = Worker::new(settings, Box::new(|_| {})).unwrap();
    worker.obey(Command::Send(frames));
    (worker, sent)
}

fn quiet_frame(worker: &mut Worker, sent: &mut UnboundedReceiver<Frame>) -> Frame {
    worker.capture(&[0.0; BLOCK]);
    assert!(sent.is_empty());
    worker.capture(&[0.0; BLOCK]);
    let frame = sent.try_recv().unwrap();
    assert!(sent.is_empty());
    assert!(frame.voice);
    assert_eq!(frame.level, -127);
    frame
}

#[test]
fn pressing_discards_vad_lead_and_half_a_frame_and_bypasses_the_threshold() {
    let (mut worker, mut sent) = call(Settings {
        threshold: Some(0.0),
        ..Settings::default()
    });
    let speech = voice(1, -30.0);
    for block in speech.as_chunks::<BLOCK>().0.iter().take(9) {
        worker.capture(block);
    }
    assert!(sent.is_empty());
    worker.apply(Settings {
        push_to_talk: Some(true),
        ..worker.settings.clone()
    });
    quiet_frame(&mut worker, &mut sent);
    assert!(worker.talking);
}

#[test]
fn releasing_stops_immediately_and_the_next_press_starts_fresh() {
    let (mut worker, mut sent) = call(push(true));
    let fresh = quiet_frame(&mut worker, &mut sent);
    let speech = voice(1, -15.0);
    for block in speech.as_chunks::<BLOCK>().0.iter().take(21) {
        worker.capture(block);
    }
    assert!(sent.try_recv().unwrap().voice);
    while sent.try_recv().is_ok() {}
    worker.apply(push(false));
    assert!(!worker.talking);
    for block in speech.as_chunks::<BLOCK>().0.iter().take(15) {
        worker.capture(block);
    }
    let after: Vec<_> = std::iter::from_fn(|| sent.try_recv().ok()).collect();
    assert_eq!(after.len(), 5);
    assert!(
        after
            .iter()
            .all(|frame| !frame.voice && frame.opus == SILENCE)
    );
    worker.apply(push(true));
    let next = quiet_frame(&mut worker, &mut sent);
    assert_eq!(next.opus, fresh.opus);
    assert!(next.time > fresh.time);
}

#[test]
fn a_release_between_blocks_still_drops_the_partial_frame() {
    let (mut worker, mut sent) = call(push(true));
    worker.capture(&[0.5; BLOCK]);
    worker.apply(push(false));
    worker.apply(push(true));
    quiet_frame(&mut worker, &mut sent);
}

#[test]
fn mute_and_deafen_override_a_held_key() {
    for settings in [
        Settings {
            muted: true,
            ..push(true)
        },
        Settings {
            deafened: true,
            ..push(true)
        },
    ] {
        let (mut worker, mut sent) = call(push(true));
        quiet_frame(&mut worker, &mut sent);
        worker.apply(settings);
        assert!(!worker.talking);
        for _ in 0..16 {
            worker.capture(&[0.5; BLOCK]);
        }
        assert!(std::iter::from_fn(|| sent.try_recv().ok()).all(|frame| !frame.voice));
        worker.apply(push(true));
        quiet_frame(&mut worker, &mut sent);
    }
}

#[test]
fn a_closed_gate_still_records_voice_notes() {
    let (mut worker, sent) = call(push(false));
    worker.obey(Command::Record);
    for block in voice(1, -18.0).as_chunks::<BLOCK>().0 {
        worker.capture(block);
    }
    let note = worker.recorder.take().unwrap().finish();
    assert!(note.waveform.iter().any(|level| *level > 0));
    assert!(sent.is_empty());
    assert!(!worker.talking);
}
