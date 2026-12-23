use super::*;

fn tone(rate: u32, samples: usize) -> Vec<f32> {
    (0..samples)
        .map(|index| (index as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin())
        .collect()
}

fn crossings(samples: &[f32]) -> usize {
    samples
        .windows(2)
        .filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0)
        .count()
}

#[test]
fn keeps_length_and_pitch() {
    for rate in [16_000, 44_100, 48_000, 96_000] {
        let mut resampler = Resampler::<1>::new(rate, 48_000);
        let mut out = Vec::new();
        for sample in tone(rate, rate as usize) {
            resampler.feed([sample], |[sample]| out.push(sample));
        }
        assert!(out.len().abs_diff(48_000) <= 1, "{rate}: {}", out.len());
        assert!(crossings(&out).abs_diff(440) <= 1, "{rate}");
        assert!(out.iter().all(|sample| sample.abs() < 1.02), "{rate}");
    }
}

#[test]
fn pulls_as_much_as_it_needs() {
    let mut resampler = Resampler::<2>::new(48_000, 44_100);
    let mut taken = 0;
    for _ in 0..44_100 {
        resampler.pull(|| {
            taken += 1;
            [0.0; 2]
        });
    }
    assert!(48_000_i32.abs_diff(taken) <= 2, "{taken}");
}

#[test]
fn leaves_matching_rates_alone() {
    let mut resampler = Resampler::<1>::new(48_000, 48_000);
    let input = tone(48_000, 480);
    let mut out = Vec::new();
    for sample in &input {
        resampler.feed([*sample], |[sample]| out.push(sample));
    }
    assert_eq!(out[2..], input[..478]);
}
