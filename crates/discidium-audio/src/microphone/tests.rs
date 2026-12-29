use super::*;

const THRESHOLD: Option<f32> = Some(-50.0);

fn tone(start: usize, volume: f32) -> [f32; BLOCK] {
    std::array::from_fn(|i| {
        ((start + i) as f32 * 300.0 * std::f32::consts::TAU / RATE as f32).sin() * volume
    })
}

fn feed(
    microphone: &mut Microphone,
    blocks: usize,
    volume: f32,
    threshold: Option<f32>,
) -> Vec<Frame> {
    let mut sent = Vec::new();
    for block in 0..blocks {
        microphone.process(&tone(block * BLOCK, volume), threshold, |frame| {
            sent.push(frame)
        });
    }
    sent
}

#[test]
fn sends_speech_with_what_came_just_before_it() {
    let mut microphone = Microphone::new(64_000, Gate::Activity).unwrap();
    assert!(feed(&mut microphone, 20, 0.0, THRESHOLD).is_empty());
    let sent = feed(&mut microphone, 2, 0.5, THRESHOLD);
    assert!(microphone.is_open());
    assert_eq!(sent.len(), LEAD + 1);
    let times: Vec<u32> = sent.iter().map(|frame| frame.time).collect();
    assert_eq!(times, [7 * 960, 8 * 960, 9 * 960, 10 * 960]);
    assert!(sent.iter().all(|frame| frame.voice));
    assert_eq!(sent[3].level, -10);
}

#[test]
fn ends_speech_with_silence_and_then_nothing() {
    let mut microphone = Microphone::new(64_000, Gate::Activity).unwrap();
    feed(&mut microphone, 10, 0.5, THRESHOLD);
    let after = feed(&mut microphone, 100, 0.0, THRESHOLD);
    let silent = after.iter().filter(|frame| frame.opus == SILENCE).count();
    assert_eq!(silent, 5);
    assert!(!after.last().unwrap().voice);
    assert!(after.len() < 25);
    assert!(!microphone.is_open());
}

#[test]
fn resuming_speech_never_reuses_a_silence_timestamp() {
    for quiet in 1..=TRAILING_SILENCE as usize {
        for gate in [Gate::Activity, Gate::Held] {
            let mut microphone = Microphone::new(64_000, gate).unwrap();
            let mut sent = feed(&mut microphone, 2, 0.5, THRESHOLD);
            if gate == Gate::Held {
                microphone.set_gate(Gate::Closed);
            } else {
                sent.extend(feed(
                    &mut microphone,
                    2 * (HOLD as usize - 1),
                    0.0,
                    THRESHOLD,
                ));
            }
            let silence = feed(&mut microphone, 2 * quiet, 0.0, THRESHOLD);
            assert_eq!(silence.len(), quiet);
            assert!(
                silence
                    .iter()
                    .all(|frame| !frame.voice && frame.opus == SILENCE)
            );
            sent.extend(silence);
            microphone.set_gate(gate);
            let resumed = feed(&mut microphone, 2, 0.5, THRESHOLD);
            assert_eq!(resumed.len(), 1);
            assert!(resumed[0].voice);
            sent.extend(resumed);
            for pair in sent.windows(2) {
                assert_eq!(pair[1].time, pair[0].time + FRAME_TIME);
            }
        }
    }
}

#[test]
fn muting_stops_at_once_and_leaks_nothing_later() {
    let mut microphone = Microphone::new(64_000, Gate::Activity).unwrap();
    feed(&mut microphone, 10, 0.5, THRESHOLD);
    microphone.set_gate(Gate::Closed);
    let after = feed(&mut microphone, 40, 0.5, THRESHOLD);
    assert!(after.iter().all(|frame| frame.opus == SILENCE));
    microphone.set_gate(Gate::Activity);
    assert_eq!(feed(&mut microphone, 2, 0.5, THRESHOLD).len(), 1);
}

#[test]
fn a_steady_hum_is_not_speech() {
    let mut microphone = Microphone::new(64_000, Gate::Activity).unwrap();
    let sent = feed(&mut microphone, 300, 0.02, None);
    assert!(sent.len() < 30, "{} frames", sent.len());
}

#[test]
fn levels_are_whole_decibels() {
    assert_eq!(whole(0.0), 0);
    assert_eq!(whole(-9.03), -10);
    assert_eq!(whole(-500.0), -127);
    assert!((decibels(&[0.5; 480]) + 6.02).abs() < 0.01);
    assert!((decibels(&[]) - QUIETEST).abs() < f32::EPSILON);
}
