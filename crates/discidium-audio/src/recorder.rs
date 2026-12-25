use opus::{Application, Bitrate, Channels, Encoder, Signal};
use tracing::warn;

use crate::microphone::decibels;
use crate::ogg::OggOpus;
use crate::{BLOCK, RATE};

const BITRATE: i32 = 32_000;
const FRAME: usize = BLOCK * 2;
const LARGEST_PACKET: usize = 1_275;
const USUAL_LOOKAHEAD: u16 = 312;
const BLOCKS_PER_LEVEL: usize = 10;
const MOST_LEVELS: usize = 256;
const QUIET: f32 = -60.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    pub ogg: Vec<u8>,
    pub seconds: f64,
    pub waveform: Vec<u8>,
}

pub struct Recorder {
    encoder: Encoder,
    file: OggOpus,
    skipped: u16,
    waiting: Vec<f32>,
    blocks: u64,
    level: Vec<f32>,
    levels: Vec<u8>,
}

fn level(samples: &[f32]) -> u8 {
    let share = (1.0 - decibels(samples) / QUIET).clamp(0.0, 1.0);
    (0..=u8::MAX)
        .rev()
        .find(|step| f32::from(*step) <= share * f32::from(u8::MAX))
        .unwrap_or_default()
}

fn shorten(levels: &[u8]) -> Vec<u8> {
    if levels.len() <= MOST_LEVELS {
        return levels.to_vec();
    }
    (0..MOST_LEVELS)
        .filter_map(|index| {
            let edge = |index: usize| index * levels.len() / MOST_LEVELS;
            levels.get(edge(index)..edge(index + 1))?.iter().max()
        })
        .copied()
        .collect()
}

impl Recorder {
    pub fn new() -> opus::Result<Self> {
        let mut encoder = Encoder::new(RATE, Channels::Mono, Application::Voip)?;
        encoder.set_bitrate(Bitrate::Bits(BITRATE))?;
        encoder.set_signal(Signal::Voice)?;
        let skipped = u16::try_from(encoder.get_lookahead()?).unwrap_or(USUAL_LOOKAHEAD);
        Ok(Self {
            encoder,
            file: OggOpus::new(1, skipped, RATE),
            skipped,
            waiting: Vec::with_capacity(FRAME),
            blocks: 0,
            level: Vec::new(),
            levels: Vec::new(),
        })
    }

    pub fn seconds(&self) -> f64 {
        self.blocks as f64 * BLOCK as f64 / f64::from(RATE)
    }

    pub fn add(&mut self, block: &[f32; BLOCK]) -> Option<u8> {
        self.blocks += 1;
        self.waiting.extend(block);
        if self.waiting.len() >= FRAME {
            self.encode();
        }
        self.level.extend(block);
        if self.level.len() < BLOCK * BLOCKS_PER_LEVEL {
            return None;
        }
        self.end_level()
    }

    fn end_level(&mut self) -> Option<u8> {
        let level = level(&std::mem::take(&mut self.level));
        self.levels.push(level);
        Some(level)
    }

    fn encode(&mut self) {
        let mut frame = std::mem::replace(&mut self.waiting, Vec::with_capacity(FRAME));
        frame.resize(FRAME, 0.0);
        match self.encoder.encode_vec_float(&frame, LARGEST_PACKET) {
            Ok(packet) => self.file.push(&packet, FRAME as u64),
            Err(error) => warn!(%error, "recorded audio not encoded"),
        }
    }

    pub fn finish(mut self) -> Recording {
        let seconds = self.seconds();
        if !self.waiting.is_empty() {
            self.encode();
        }
        self.encode();
        if !self.level.is_empty() {
            self.end_level();
        }
        let samples = self.blocks * BLOCK as u64;
        Recording {
            ogg: self.file.finish(u64::from(self.skipped) + samples),
            seconds,
            waveform: shorten(&self.levels),
        }
    }
}

#[cfg(test)]
mod tests;
