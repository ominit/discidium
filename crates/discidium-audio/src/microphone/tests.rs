use super::*;

const ALWAYS: Gate = Gate {
    muted: false,
    threshold: Some(-50.0),
};

fn tone(start: usize, volume: f32) -> Vec<f32> {
    (start..start + BLOCK)
        .map(|index| (index as f32 * 300.0 * std::f32::consts::TAU / RATE as f32).sin() * volume)
        .collect()
}

fn feed(microphone: &mut Microphone, blocks: usize, volume: f32, gate: &Gate) -> Vec<Frame> {
    let mut sent = Vec::new();
    for block in 0..blocks {
        microphone.process(&tone(block * BLOCK, volume), gate, |frame| sent.push(frame));
    }
    sent
}

#[test]
fn sends_speech_with_what_came_just_before_it() {
    let mut microphone = Microphone::new(64_000).unwrap();
    assert!(feed(&mut microphone, 20, 0.0, &ALWAYS).is_empty());
    let sent = feed(&mut microphone, 2, 0.5, &ALWAYS);
    assert!(microphone.is_open());
    assert_eq!(sent.len(), LEAD + 1);
    let times: Vec<u32> = sent.iter().map(|frame| frame.time).collect();
    assert_eq!(times, [7 * 960, 8 * 960, 9 * 960, 10 * 960]);
    assert!(sent.iter().all(|frame| frame.voice));
    assert_eq!(sent[3].level, -10);
}

#[test]
fn ends_speech_with_silence_and_then_nothing() {
    let mut microphone = Microphone::new(64_000).unwrap();
    feed(&mut microphone, 10, 0.5, &ALWAYS);
    let after = feed(&mut microphone, 100, 0.0, &ALWAYS);
    let silent = after.iter().filter(|frame| frame.opus == SILENCE).count();
    assert_eq!(silent, 5);
    assert!(!after.last().unwrap().voice);
    assert!(after.len() < 25);
    assert!(!microphone.is_open());
}

#[test]
fn muting_stops_at_once_and_leaks_nothing_later() {
    let mut microphone = Microphone::new(64_000).unwrap();
    feed(&mut microphone, 10, 0.5, &ALWAYS);
    let muted = Gate {
        muted: true,
        threshold: Some(-50.0),
    };
    let after = feed(&mut microphone, 40, 0.5, &muted);
    assert!(after.iter().all(|frame| frame.opus == SILENCE));
    assert_eq!(feed(&mut microphone, 2, 0.5, &ALWAYS).len(), 1);
}

#[test]
fn a_steady_hum_is_not_speech() {
    let mut microphone = Microphone::new(64_000).unwrap();
    let automatic = Gate {
        muted: false,
        threshold: None,
    };
    let sent = feed(&mut microphone, 300, 0.02, &automatic);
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
