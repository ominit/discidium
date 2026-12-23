use std::collections::VecDeque;

use discidium_voice::{Frame, SILENCE};
use earshot::Detector;
use opus::{Application, Bitrate, Channels, Encoder, Signal};
use tracing::warn;

use crate::{BLOCK, RATE};

const FRAME: usize = BLOCK * 2;
const FRAME_TIME: u32 = 960;
const LARGEST_PACKET: usize = 1_275;
const DETECT: usize = 256;
const HOLD: u32 = 15;
const LEAD: usize = 3;
const TRAILING_SILENCE: u32 = 5;
const QUIETEST: f32 = -127.0;
const EXPECTED_LOSS: i32 = 10;

pub struct Microphone {
    encoder: Encoder,
    detector: Box<Detector>,
    listening: VecDeque<f32>,
    frame: Vec<f32>,
    lead: VecDeque<(u32, f32, Vec<f32>)>,
    time: u32,
    heard: bool,
    hold: u32,
    trailing: u32,
    open: bool,
}

pub struct Gate {
    pub muted: bool,
    pub threshold: Option<f32>,
}

pub fn decibels(samples: &[f32]) -> f32 {
    let energy: f32 = samples.iter().map(|sample| sample * sample).sum();
    let mean = energy / samples.len().max(1) as f32;
    (10.0 * mean.max(f32::MIN_POSITIVE).log10()).clamp(QUIETEST, 0.0)
}

fn whole(level: f32) -> i8 {
    (-127..=0)
        .rev()
        .find(|whole| f32::from(*whole) <= level)
        .unwrap_or(-127)
}

impl Microphone {
    pub fn new(bitrate: i32) -> opus::Result<Self> {
        let mut encoder = Encoder::new(RATE, Channels::Mono, Application::Voip)?;
        encoder.set_bitrate(Bitrate::Bits(bitrate))?;
        encoder.set_signal(Signal::Voice)?;
        encoder.set_inband_fec(true)?;
        encoder.set_packet_loss_perc(EXPECTED_LOSS)?;
        Ok(Self {
            encoder,
            detector: Detector::default_boxed(),
            listening: VecDeque::new(),
            frame: Vec::with_capacity(FRAME),
            lead: VecDeque::new(),
            time: 0,
            heard: false,
            hold: 0,
            trailing: 0,
            open: false,
        })
    }

    pub const fn is_open(&self) -> bool {
        self.open
    }

    pub fn set_bitrate(&mut self, bitrate: i32) {
        if let Err(error) = self.encoder.set_bitrate(Bitrate::Bits(bitrate)) {
            warn!(%error, bitrate, "bitrate not changed");
        }
    }

    pub fn process(&mut self, block: &[f32], gate: &Gate, mut send: impl FnMut(Frame)) {
        self.detect(block, gate);
        self.frame.extend_from_slice(block);
        if self.frame.len() < FRAME {
            return;
        }
        let samples = std::mem::replace(&mut self.frame, Vec::with_capacity(FRAME));
        let time = self.time;
        self.time = self.time.wrapping_add(FRAME_TIME);
        let level = decibels(&samples);

        let talking = std::mem::take(&mut self.heard) && !gate.muted;
        self.hold = if gate.muted {
            0
        } else if talking {
            HOLD
        } else {
            self.hold.saturating_sub(1)
        };
        let was_open = std::mem::replace(&mut self.open, self.hold > 0);
        if !self.open {
            if was_open {
                self.trailing = TRAILING_SILENCE;
            }
            if self.trailing > 0 {
                self.trailing -= 1;
                send(Frame {
                    opus: SILENCE.to_vec(),
                    time,
                    level: whole(QUIETEST),
                    voice: false,
                });
            }
            if gate.muted {
                self.lead.clear();
            } else {
                self.lead.push_back((time, level, samples));
                if self.lead.len() > LEAD {
                    self.lead.pop_front();
                }
            }
            return;
        }
        self.trailing = 0;
        let lead = std::mem::take(&mut self.lead);
        for (time, level, samples) in lead.into_iter().chain([(time, level, samples)]) {
            match self.encoder.encode_vec_float(&samples, LARGEST_PACKET) {
                Ok(opus) => send(Frame {
                    opus,
                    time,
                    level: whole(level),
                    voice: true,
                }),
                Err(error) => warn!(%error, "microphone audio not encoded"),
            }
        }
    }

    fn detect(&mut self, block: &[f32], gate: &Gate) {
        if let Some(threshold) = gate.threshold {
            self.heard |= decibels(block) >= threshold;
            return;
        }
        self.listening.extend(
            block
                .chunks(3)
                .map(|chunk| chunk.iter().sum::<f32>() / chunk.len() as f32),
        );
        while self.listening.len() >= DETECT {
            let frame: Vec<f32> = self.listening.drain(..DETECT).collect();
            self.heard |= self.detector.predict(frame.as_slice()).is_voice();
        }
    }
}

#[cfg(test)]
mod tests;
