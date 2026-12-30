mod chime;
mod device;
mod engine;
mod microphone;
mod ogg;
mod player;
mod recorder;
mod rehearsal;
mod resample;
mod ring;
mod speaker;
mod stream;
mod stretch;
mod track;

pub use chime::Chime;
pub use device::{DeviceInfo, Devices};
pub use engine::{AudioEvent, Engine, Settings};
pub use player::{Playback, Progress};
pub use recorder::Recording;
pub use ring::Ring;
pub use stream::{MediaFeed, StreamEncoder};

const RATE: u32 = discidium_voice::SAMPLE_RATE;
const BLOCK: usize = 480;
