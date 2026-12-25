use super::*;
use crate::track::tests::crossings;

fn tone(seconds: usize) -> Vec<[f32; 2]> {
    (0..seconds * 48_000)
        .map(|index| {
            let sample = (index as f32 / 48_000.0 * 220.0 * std::f32::consts::TAU).sin() * 0.5;
            [sample, sample]
        })
        .collect()
}

fn stretched(percent: u16, input: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut stretch = Stretch::new(percent);
    let mut output = Vec::new();
    for chunk in input.chunks(1_000) {
        stretch.push(chunk);
        while let Some(frames) = stretch.pull(false) {
            output.extend(frames);
        }
    }
    while let Some(frames) = stretch.pull(true) {
        output.extend(frames);
    }
    output
}

#[test]
fn normal_speed_changes_nothing() {
    let input = tone(1);
    assert_eq!(stretched(100, &input), input);
}

#[test]
fn faster_is_shorter_at_the_same_pitch() {
    let input = tone(4);
    for (percent, length) in [(150, 128_000.0_f32), (200, 96_000.0)] {
        let output = stretched(percent, &input);
        let frames = output.len() as f32;
        assert!((frames - length).abs() < 1_500.0, "{percent}: {frames}");
        let pitch = crossings(&output) as f32 / (frames / 48_000.0);
        assert!((pitch - 220.0).abs() < 4.0, "{percent}: {pitch} Hz");
        let loudest = output
            .iter()
            .fold(0.0_f32, |most, [left, _]| most.max(left.abs()));
        assert!((0.45..0.55).contains(&loudest), "{percent}: {loudest}");
    }
}
