use std::collections::VecDeque;

use sonora::AudioProcessing;

use crate::BLOCK;
use crate::microphone::Ear;

const DELAY: usize = BLOCK * 4;
const LONGEST_DELAY: usize = BLOCK * 12;
const SMOOTHING: f32 = 1.0 / 100.0;
const HOWL_ENERGY: f32 = 0.025;
const HOWL_BOOST: f32 = 4.0;
const SETTLE: u32 = 100;

pub struct Rehearsal {
    ear: Ear,
    blocks: u32,
    would_send: bool,
    call_processing: AudioProcessing,
    waiting: VecDeque<f32>,
    playing: bool,
    picked_up: f32,
    played: f32,
    silent_for: u32,
    volume: f32,
}

fn energy(block: &[f32; BLOCK]) -> f32 {
    block.iter().map(|sample| sample * sample).sum::<f32>() / BLOCK as f32
}

impl Rehearsal {
    pub fn new(call_processing: AudioProcessing) -> Self {
        Self {
            ear: Ear::new(),
            blocks: 0,
            would_send: false,
            call_processing,
            waiting: VecDeque::with_capacity(LONGEST_DELAY + BLOCK),
            playing: false,
            picked_up: 0.0,
            played: 0.0,
            silent_for: 0,
            volume: 1.0,
        }
    }

    pub fn finish(self) -> AudioProcessing {
        self.call_processing
    }

    pub const fn would_send(&self) -> bool {
        self.would_send
    }

    pub fn add(&mut self, raw: &[f32; BLOCK], clean: &[f32; BLOCK], threshold: Option<f32>) {
        self.ear.listen(clean, threshold);
        self.blocks += 1;
        if self.blocks.is_multiple_of(2) {
            self.would_send = self.ear.end_frame(false);
        }
        if self.silent_for > 0 {
            self.silent_for -= 1;
            return;
        }
        self.picked_up += SMOOTHING * (energy(raw) - self.picked_up);
        self.played += SMOOTHING * (energy(clean) * self.volume.powi(2) - self.played);
        if self.played > HOWL_ENERGY && self.played > self.picked_up * HOWL_BOOST {
            self.break_howl();
            return;
        }
        self.waiting
            .extend(clean.iter().map(|sample| sample * self.volume));
        if self.waiting.len() > LONGEST_DELAY {
            self.waiting.drain(..self.waiting.len() - DELAY);
        }
    }

    fn break_howl(&mut self) {
        self.volume /= 2.0;
        self.silent_for = SETTLE;
        self.waiting.clear();
        self.playing = false;
        self.picked_up = 0.0;
        self.played = 0.0;
    }

    pub fn mix(&mut self, mixed: &mut [f32; BLOCK * 2], volume: f32) {
        if self.waiting.len() < BLOCK {
            self.playing = false;
        } else if self.waiting.len() >= DELAY {
            self.playing = true;
        }
        if !self.playing {
            return;
        }
        let voice = self.waiting.drain(..BLOCK);
        for (pair, sample) in mixed.as_chunks_mut::<2>().0.iter_mut().zip(voice) {
            for total in pair {
                *total = sample.mul_add(volume, *total).clamp(-1.0, 1.0);
            }
        }
    }
}

#[cfg(test)]
mod tests;
