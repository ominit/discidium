mod decode;
mod encode;
mod player;

pub use encode::Encoder;
pub use player::Player;

use discidium_voice::Turn;

const FRAME_BOUNDS: (u32, u32) = (4_096, 2_304);
const MOST_PIXELS: u32 = FRAME_BOUNDS.0 * FRAME_BOUNDS.1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Quality {
    pub resolution: Resolution,
    pub frame_rate: FrameRate,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Resolution {
    P480,
    #[default]
    P720,
    P1080,
    P1440,
    Source,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FrameRate {
    #[default]
    Fps15,
    Fps30,
    Fps60,
}

impl FrameRate {
    pub const fn fps(self) -> u32 {
        match self {
            Self::Fps15 => 15,
            Self::Fps30 => 30,
            Self::Fps60 => 60,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Matrix {
    Bt601,
    Bt709,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub turn: Turn,
    pub matrix: Matrix,
    pub full_range: bool,
    pub planes: [Vec<u8>; 2],
}
