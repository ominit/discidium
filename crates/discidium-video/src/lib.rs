mod decode;
mod encode;
mod player;

pub use encode::Encoder;
pub use player::Player;

use discidium_voice::Turn;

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
