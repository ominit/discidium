use std::collections::VecDeque;

use tokio::sync::mpsc::unbounded_channel;

use super::sounds::{ending, voice};
use super::*;

fn testing(on: bool) -> Settings {
    Settings {
        testing: on,
        threshold: Some(-45.0),
        ..Settings::default()
    }
}

fn worker(settings: Settings) -> Worker {
    Worker::new(settings, Box::new(|_| {})).unwrap()
}

fn talk(worker: &mut Worker, sound: &[f32], room: f32) -> Vec<f32> {
    let mut air = VecDeque::from(vec![0.0; BLOCK * 4]);
    let mut played = Vec::new();
    for block in sound.as_chunks::<BLOCK>().0 {
        let spoken = worker.speak();
        let left: Vec<f32> = spoken
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| pair[0])
            .collect();
        let picked_up: [f32; BLOCK] = std::array::from_fn(|at| {
            let echo: f32 = air.pop_front().unwrap_or_default();
            echo.mul_add(room, block[at]).clamp(-1.0, 1.0)
        });
        air.extend(&left);
        worker.capture(&picked_up);
        played.extend(left);
    }
    played
}

#[test]
fn a_test_sends_nothing_and_plays_your_voice_back() {
    let (frames, mut sent) = unbounded_channel();
    let mut worker = worker(testing(false));
    worker.obey(Command::Send(frames));
    let speech = voice(2, -20.0);
    assert!(decibels(&talk(&mut worker, &speech, 0.0)) < -100.0);
    let mut voiced = || {
        let frames = std::iter::from_fn(|| sent.try_recv().ok());
        frames.filter(|frame| frame.voice).count()
    };
    assert!(voiced() > 50);
    worker.obey(Command::Set(Box::new(testing(true))));
    let played = talk(&mut worker, &speech, 0.0);
    assert_eq!(voiced(), 0);
    assert!(!worker.talking);
    assert!(decibels(&played) > -30.0, "{}", decibels(&played));
    worker.obey(Command::Set(Box::new(testing(false))));
    assert!(decibels(&talk(&mut worker, &speech, 0.0)) < -100.0);
    assert!(voiced() > 50);
}

#[test]
fn microphone_test_plays_back_regardless_of_the_push_to_talk_key() {
    for held in [false, true] {
        let mut worker = worker(Settings {
            push_to_talk: Some(held),
            ..testing(true)
        });
        let (frames, sent) = unbounded_channel();
        worker.obey(Command::Send(frames));
        let played = talk(&mut worker, &voice(1, -20.0), 0.0);
        assert!(decibels(&played) > -30.0);
        assert!(!worker.talking);
        assert!(sent.is_empty());
    }
}

#[test]
fn you_can_test_while_muted() {
    let mut worker = worker(Settings {
        muted: true,
        deafened: true,
        ..testing(true)
    });
    let played = talk(&mut worker, &voice(2, -20.0), 0.0);
    assert!(decibels(&played) > -30.0, "{}", decibels(&played));
}

#[test]
fn a_test_plays_nobody_else() {
    assert!(loudness(testing(true), Source::Voice(GRACE)).0 < 0.001);
    assert!(loudness(testing(true), Source::Stream(GRACE)).0 < 0.001);
    assert!(loudness(testing(false), Source::Voice(GRACE)).0 > 0.2);
}

#[test]
fn the_meter_says_whether_others_would_hear_you() {
    let told = Arc::<Mutex<Vec<bool>>>::default();
    let list = Arc::clone(&told);
    let notify = move |event| {
        if let AudioEvent::Level { would_send, .. } = event {
            list.lock().unwrap().push(would_send);
        }
    };
    let mut worker = Worker::new(testing(true), Box::new(notify)).unwrap();
    let mut after = |sound: &[f32]| {
        talk(&mut worker, sound, 0.0);
        worker.metered = Instant::now().checked_sub(METER).unwrap();
        worker.capture(&[0.0; BLOCK]);
        told.lock().unwrap().last().copied()
    };
    assert_eq!(after(&voice(1, -20.0)), Some(true));
    assert_eq!(after(&vec![0.0; BLOCK * 60]), Some(false));
}

#[test]
fn your_own_voice_does_not_spoil_the_echo_canceller() {
    let speech = voice(6, -28.0);
    let played = |echo_cancellation| {
        let settings = Settings {
            echo_cancellation,
            ..testing(true)
        };
        talk(&mut worker(settings), &speech, 0.0)
    };
    let (with, without) = (played(true), played(false));
    let frames = with.chunks(BLOCK * 2).zip(without.chunks(BLOCK * 2));
    let cut = frames
        .map(|(with, without)| (decibels(with), decibels(without)))
        .filter(|(with, without)| *without > -35.0 && without - with > 6.0)
        .count();
    assert!(cut < 10, "{cut} frames");
}

#[test]
fn a_test_leaves_no_trace_in_the_call() {
    let speech = voice(2, -30.0);
    let after = |test: bool| {
        let mut worker = worker(testing(false));
        talk(&mut worker, &speech, 0.0);
        if test {
            worker.obey(Command::Set(Box::new(testing(true))));
            talk(&mut worker, &voice(2, -12.0), 0.5);
            worker.obey(Command::Set(Box::new(testing(false))));
        }
        let blocks = speech.as_chunks::<BLOCK>().0.iter();
        blocks
            .flat_map(|block| worker.clean(block))
            .collect::<Vec<_>>()
    };
    assert!(after(true) == after(false));
}

#[test]
fn a_test_on_loud_speakers_does_not_howl() {
    for level in [-55.0, -45.0] {
        for room in [0.1, 0.4, 0.6] {
            let mut sound = voice(6, level);
            sound.resize(sound.len() + 48_000 * 6, 0.0);
            let played = talk(&mut worker(testing(true)), &sound, room);
            let left = decibels(ending(&played));
            assert!(left < -60.0, "voice {level}, room {room}: {left}");
        }
    }
}

#[test]
fn a_test_never_quiets_an_ordinary_voice() {
    for level in [-45.0, -35.0, -30.0, -25.0, -20.0, -15.0] {
        let sound = voice(6, level);
        let played = talk(&mut worker(testing(true)), &sound, 0.0);
        let mut same = worker(testing(true));
        let blocks = sound.as_chunks::<BLOCK>().0.iter();
        let expected: Vec<f32> = blocks.flat_map(|block| same.clean(block)).collect();
        let quieter = decibels(&expected) - decibels(&played);
        assert!(quieter < 1.0, "voice {level}: {quieter} dB quieter");
    }
}
