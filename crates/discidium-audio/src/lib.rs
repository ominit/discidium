mod chime;
mod device;
mod engine;
mod microphone;
mod resample;
mod speaker;

pub use chime::Chime;
pub use device::{DeviceInfo, Devices};
pub use engine::{AudioEvent, Engine, Settings};

const RATE: u32 = discidium_voice::SAMPLE_RATE;
const BLOCK: usize = 480;
