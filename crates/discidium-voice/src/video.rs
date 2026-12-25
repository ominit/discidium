mod assembly;
mod tracks;

use std::collections::BTreeMap;

use discidium_model::UserId;

pub use tracks::{Layer, Tracks, Wants};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264,
    Vp8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Turn {
    #[default]
    Upright,
    Right,
    Half,
    Left,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Encoded {
    pub user: UserId,
    pub codec: Codec,
    pub turn: Turn,
    pub keyframe: bool,
    pub data: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Camera {
    Off,
    Paused,
    On,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Show(BTreeMap<UserId, f64>),
    Keyframe(UserId),
}

pub struct Packet {
    pub sequence: u64,
    pub time: u64,
    pub marker: bool,
    pub codec: Codec,
    pub turn: Option<Turn>,
    pub payload: std::sync::Arc<[u8]>,
}
