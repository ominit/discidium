use crate::{BLOCK, RATE};

const VOLUME: f32 = 0.12;
const NOTE: usize = 4_320;
const FADE: f32 = 0.002;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chime {
    Joined,
    Left,
    Muted,
    Unmuted,
    Deafened,
    Undeafened,
}

impl Chime {
    const fn notes(self) -> [f32; 2] {
        match self {
            Self::Joined => [523.25, 783.99],
            Self::Left => [783.99, 523.25],
            Self::Muted => [440.0, 349.23],
            Self::Unmuted => [349.23, 440.0],
            Self::Deafened => [349.23, 261.63],
            Self::Undeafened => [261.63, 349.23],
        }
    }
}

pub struct Playing {
    chime: Chime,
    at: usize,
}

impl Playing {
    pub const fn new(chime: Chime) -> Self {
        Self { chime, at: 0 }
    }

    pub fn mix(&mut self, block: &mut [f32]) -> bool {
        let notes = self.chime.notes();
        for frame in block.as_chunks_mut::<2>().0 {
            let Some(pitch) = notes.get(self.at / NOTE) else {
                return false;
            };
            let within = (self.at % NOTE) as f32 / RATE as f32;
            let length = NOTE as f32 / RATE as f32;
            let envelope = (within / FADE).min(1.0) * (1.0 - within / length).powi(2);
            let wave = (within * pitch * std::f32::consts::TAU).sin();
            for sample in frame {
                *sample = (wave * envelope).mul_add(VOLUME, *sample);
            }
            self.at += 1;
        }
        self.at + BLOCK < NOTE * notes.len() + BLOCK
    }
}
