use discidium_voice::Frame;
use opus::{Application, Bitrate, Channels, Encoder};

use crate::microphone::decibels;
use crate::{BLOCK, RATE};

pub struct MediaFeed {
    samples: rtrb::Consumer<f32>,
}

impl MediaFeed {
    pub(crate) fn new() -> (rtrb::Producer<f32>, Self) {
        let (write, samples) = rtrb::RingBuffer::new(4 * StreamEncoder::SAMPLES);
        (write, Self { samples })
    }

    pub fn mix(&mut self, out: &mut [f32; StreamEncoder::SAMPLES]) -> bool {
        let mut frame = [0.0; StreamEncoder::SAMPLES];
        while self.samples.slots() >= 3 * frame.len() {
            let _ = self.samples.pop_entire_slice(&mut frame);
        }
        if self.samples.pop_entire_slice(&mut frame).is_err() || frame.iter().all(|s| *s == 0.0) {
            return false;
        }
        for (sum, sample) in out.iter_mut().zip(frame) {
            *sum = (*sum + sample).clamp(-1.0, 1.0);
        }
        true
    }
}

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
