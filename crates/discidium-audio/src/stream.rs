use discidium_voice::Frame;
use opus::{Application, Bitrate, Channels, Encoder};

use crate::microphone::decibels;
use crate::{BLOCK, RATE};

pub struct StreamEncoder {
    encoder: Encoder,
}

impl StreamEncoder {
    pub const SAMPLES: usize = BLOCK * 2 * 2;

    pub fn new() -> opus::Result<Self> {
        let mut encoder = Encoder::new(RATE, Channels::Stereo, Application::Audio)?;
        encoder.set_bitrate(Bitrate::Bits(128_000))?;
        Ok(Self { encoder })
    }

    pub fn encode(&mut self, samples: &[f32; Self::SAMPLES], time: u32) -> opus::Result<Frame> {
        let level = decibels(samples).round();
        Ok(Frame {
            opus: self.encoder.encode_vec_float(samples, 1_275)?,
            time,
            level: (-127..=0).find(|db| f32::from(*db) >= level).unwrap_or(0),
            voice: false,
        })
    }
}

#[cfg(test)]
mod tests;
