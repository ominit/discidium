const SECOND: usize = 48_000;

fn at_level(sound: Vec<f32>, level: f32) -> Vec<f32> {
    let energy = sound.iter().map(|sample| sample * sample).sum::<f32>();
    let factor = 10.0_f32.powf(level / 20.0) / (energy / sound.len() as f32).sqrt();
    sound.into_iter().map(|sample| sample * factor).collect()
}

pub(super) fn fan(seconds: usize, level: f32) -> Vec<f32> {
    let mut state = 12_345_u32;
    let mut low = 0.0_f32;
    let noise = (0..seconds * SECOND)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let white = (state as f32 / u32::MAX as f32).mul_add(2.0, -1.0);
            low += 0.1 * (white - low);
            0.1f32.mul_add(white, low)
        })
        .collect();
    at_level(noise, level)
}

pub(super) fn voice(seconds: usize, level: f32) -> Vec<f32> {
    const VOWELS: [[f32; 3]; 4] = [
        [730.0, 1_090.0, 2_440.0],
        [270.0, 2_290.0, 3_010.0],
        [300.0, 870.0, 2_240.0],
        [530.0, 1_840.0, 2_480.0],
    ];
    const SYLLABLE: usize = SECOND / 4;
    let mut phase = 0.0_f32;
    let mut memory = [[0.0_f32; 2]; 3];
    let speech = (0..seconds * SECOND)
        .map(|at| {
            let within = (at % SYLLABLE) as f32 / SYLLABLE as f32;
            let syllable = at / SYLLABLE;
            let speaking = syllable % 6 != 5;
            let loudness = if speaking {
                (within * std::f32::consts::PI).sin()
            } else {
                0.0
            };
            let pitch = 20.0f32.mul_add((at as f32 / SECOND as f32 * 5.0).sin(), 120.0);
            phase += pitch / SECOND as f32;
            let pulse = if phase >= 1.0 {
                phase -= 1.0;
                1.0
            } else {
                0.0
            };
            let formants = VOWELS[syllable % VOWELS.len()];
            let mut sample = pulse;
            for (formant, [last, before]) in formants.iter().zip(&mut memory) {
                let radius = (-std::f32::consts::PI * 90.0 / SECOND as f32).exp();
                let angle = std::f32::consts::TAU * formant / SECOND as f32;
                let next = (2.0 * radius * angle.cos())
                    .mul_add(*last, (-radius * radius).mul_add(*before, sample));
                *before = *last;
                *last = next;
                sample = next;
            }
            sample * loudness
        })
        .collect();
    at_level(speech, level)
}

pub(super) fn together(one: &[f32], other: &[f32]) -> Vec<f32> {
    one.iter().zip(other).map(|(a, b)| a + b).collect()
}

pub(super) fn ending(sound: &[f32]) -> &[f32] {
    &sound[sound.len() - 2 * SECOND..]
}
