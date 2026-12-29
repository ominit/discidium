use std::collections::{BTreeMap, VecDeque};

use discidium_voice::SILENCE;
use opus::{Channels, Decoder};
use tracing::debug;

use crate::{BLOCK, RATE};

const LONGEST_FRAME: usize = 5_760;
const USUAL_FRAME: usize = 960;
const SHORTEST_DELAY: usize = 2;
const LONGEST_DELAY: usize = 10;
const MAX_BACKLOG: usize = LONGEST_DELAY * 2;
const IDLE_LIMIT: usize = LONGEST_DELAY * USUAL_FRAME / BLOCK;
const MOST_CONCEALED: usize = 5;
const CALM: u32 = 500;
const CROWDED: u32 = 50;

pub type Stereo = [f32; BLOCK * 2];

pub struct Speaker {
    decoder: Decoder,
    waiting: BTreeMap<u64, Vec<u8>>,
    next: Option<u64>,
    ended_at: Option<u64>,
    pcm: VecDeque<f32>,
    scratch: Vec<f32>,
    frame: usize,
    delay: usize,
    concealed: usize,
    idle_blocks: usize,
    calm: u32,
    crowded: u32,
    quiet: bool,
}

impl Speaker {
    pub fn new() -> opus::Result<Self> {
        Ok(Self {
            decoder: Decoder::new(RATE, Channels::Stereo)?,
            waiting: BTreeMap::new(),
            next: None,
            ended_at: None,
            pcm: VecDeque::new(),
            scratch: vec![0.0; LONGEST_FRAME * 2],
            frame: USUAL_FRAME,
            delay: SHORTEST_DELAY,
            concealed: 0,
            idle_blocks: 0,
            calm: 0,
            crowded: 0,
            quiet: true,
        })
    }

    pub fn push(&mut self, sequence: u64, opus: Vec<u8>) {
        let cursor = self.next.or(self.ended_at);
        let late = cursor.is_some_and(|next| sequence < next);
        let expected = cursor == Some(sequence);
        let ran_dry = expected && self.concealed > 0 && !self.quiet;
        if late || ran_dry {
            self.delay = (self.delay + 1).min(LONGEST_DELAY);
            self.calm = 0;
        }
        if late {
            return;
        }
        if self.waiting.is_empty() {
            self.idle_blocks = 0;
        }
        self.waiting.insert(sequence, opus);
        if self.waiting.len() > MAX_BACKLOG {
            self.pcm.clear();
            self.skip_oldest();
        }
    }

    fn skip_oldest(&mut self) {
        if let Some((sequence, _)) = self.waiting.pop_first()
            && self.next.is_some()
        {
            self.next = Some(sequence + 1);
        }
    }

    pub const fn is_talking(&self) -> bool {
        self.next.is_some() && !self.quiet
    }

    pub fn pull(&mut self) -> Option<Stereo> {
        while self.pcm.len() < BLOCK * 2 {
            if !self.advance() {
                break;
            }
        }
        if self.pcm.is_empty() {
            return None;
        }
        let mut block = [0.0; BLOCK * 2];
        for sample in &mut block {
            *sample = self.pcm.pop_front().unwrap_or_default();
        }
        Some(block)
    }

    fn advance(&mut self) -> bool {
        let next = match self.next {
            Some(next) => next,
            None => match self.begin() {
                Some(first) => first,
                None => return false,
            },
        };
        if let Some(packet) = self.waiting.remove(&next) {
            self.concealed = 0;
            self.quiet = packet == SILENCE;
            self.next = Some(next + 1);
            self.decode(&packet, false);
            self.settle();
            return true;
        }
        let Some((&later, packet)) = self.waiting.first_key_value() else {
            return self.run_dry(next);
        };
        let gap = usize::try_from(later - next).unwrap_or(usize::MAX);
        if gap > MOST_CONCEALED {
            self.next = Some(later);
            return true;
        }
        self.next = Some(next + 1);
        if gap == 1 {
            let packet = packet.clone();
            self.decode(&packet, true);
        } else {
            self.decode(&[], false);
        }
        true
    }

    fn begin(&mut self) -> Option<u64> {
        let Some((&first, _)) = self.waiting.first_key_value() else {
            self.ended_at?;
            self.idle_blocks += 1;
            if self.idle_blocks >= IDLE_LIMIT {
                self.ended_at = None;
                self.frame = USUAL_FRAME;
                if let Err(error) = self.decoder.reset_state() {
                    debug!(%error, "audio decoder not reset");
                }
            }
            return None;
        };
        self.idle_blocks += 1;
        let waited = self.idle_blocks * BLOCK >= self.delay * USUAL_FRAME;
        if self.waiting.len() < self.delay && !waited {
            return None;
        }
        self.idle_blocks = 0;
        self.concealed = 0;
        self.next = Some(first);
        Some(first)
    }

    fn run_dry(&mut self, next: u64) -> bool {
        if self.quiet || self.concealed >= MOST_CONCEALED {
            self.next = None;
            self.ended_at = Some(next);
            self.idle_blocks = 0;
            return false;
        }
        self.concealed += 1;
        self.decode(&[], false);
        true
    }

    fn settle(&mut self) {
        self.calm += 1;
        if self.calm >= CALM {
            self.calm = 0;
            self.delay = self.delay.saturating_sub(1).max(SHORTEST_DELAY);
        }
        self.crowded = if self.waiting.len() > self.delay + 1 {
            self.crowded + 1
        } else {
            0
        };
        if self.crowded >= CROWDED {
            self.crowded = 0;
            self.skip_oldest();
        }
    }

    fn decode(&mut self, packet: &[u8], recover: bool) {
        let room = if packet.is_empty() || recover {
            self.frame * 2
        } else {
            LONGEST_FRAME * 2
        };
        let Some(output) = self.scratch.get_mut(..room) else {
            return;
        };
        match self.decoder.decode_float(packet, output, recover) {
            Ok(samples) => {
                if !packet.is_empty() && !recover {
                    self.frame = samples;
                }
                self.pcm.extend(output.iter().take(samples * 2).copied());
            }
            Err(error) => {
                debug!(%error, "audio packet not decoded");
                self.pcm.extend(std::iter::repeat_n(0.0, self.frame * 2));
            }
        }
    }
}

#[cfg(test)]
mod tests;
