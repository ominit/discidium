use crate::RATE;

const VOLUME: f32 = 0.14;
const BEAT: usize = 7_200;
const FADE: f32 = 0.004;
const REST: f32 = 0.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ring {
    Incoming,
    Outgoing,
}

impl Ring {
    const fn beats(self) -> &'static [f32] {
        match self {
            Self::Incoming => &[
                523.25, 659.26, 783.99, 659.26, 523.25, 659.26, 783.99, 1_046.5, REST, REST, REST,
                REST, REST, REST,
            ],
            Self::Outgoing => &[
                392.0, 523.25, REST, REST, REST, REST, REST, REST, REST, REST, REST, REST, REST,
                REST, REST, REST,
            ],
        }
    }
}

pub struct Ringing {
    pub ring: Ring,
    at: usize,
}

impl Ringing {
    pub const fn new(ring: Ring) -> Self {
        Self { ring, at: 0 }
    }

    pub fn mix(&mut self, block: &mut [f32]) {
        let beats = self.ring.beats();
        let length = BEAT as f32 / RATE as f32;
        for frame in block.as_chunks_mut::<2>().0 {
            let pitch = beats.get(self.at / BEAT).copied().unwrap_or(REST);
            let within = (self.at % BEAT) as f32 / RATE as f32;
            let envelope = (within / FADE).min(1.0) * (1.0 - within / length).powi(2);
            let angle = within * pitch * std::f32::consts::TAU;
            let wave = 0.25f32.mul_add((angle * 2.0).sin(), angle.sin());
            for sample in frame {
                *sample = (wave * envelope).mul_add(VOLUME, *sample);
            }
            self.at = (self.at + 1) % (BEAT * beats.len());
        }
    }
}

#[cfg(test)]
mod tests;
