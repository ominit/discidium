use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;
use std::time::{Duration, Instant};

use str0m::format::{CodecExtra, detect_h264_keyframe, detect_h264_nalu, detect_vp8_keyframe};
use str0m::unversioned::{Depacketizer, H264Depacketizer, Vp8Depacketizer};
use tracing::debug;

use super::{Codec, Packet, Turn};

const PARAMETERS: u8 = 7;
const MOST_PACKETS: usize = 4_096;
const MOST_BYTES: usize = 8 << 20;
const PATIENCE: Duration = Duration::from_millis(250);
const ASK_AGAIN: Duration = Duration::from_millis(500);
const MOST_DOUBLINGS: u32 = 3;
const STEADY: u32 = 15;

#[derive(Debug, PartialEq, Eq)]
pub struct Whole {
    pub codec: Codec,
    pub turn: Turn,
    pub keyframe: bool,
    pub data: Vec<u8>,
}

#[derive(Default)]
pub struct Assembly {
    waiting: BTreeMap<u64, Packet>,
    bytes: usize,
    openings: BTreeSet<u64>,
    next: Option<u64>,
    turn: Turn,
    stuck: Option<Instant>,
    asked: Option<Instant>,
    asks: u32,
    steady: u32,
}

impl Assembly {
    pub fn push(&mut self, packet: Packet) {
        let sequence = packet.sequence;
        if self.next.is_some_and(|next| sequence < next) {
            return;
        }
        if self.waiting.len() >= MOST_PACKETS || self.bytes >= MOST_BYTES {
            debug!("too many video packets are waiting, starting over");
            self.start_over();
        }
        if opens_keyframe(&packet) {
            self.openings.insert(sequence);
        }
        self.bytes += packet.payload.len();
        if let Some(before) = self.waiting.insert(sequence, packet) {
            self.bytes -= before.payload.len();
        }
    }

    pub fn start_over(&mut self) {
        self.waiting.clear();
        self.openings.clear();
        self.bytes = 0;
        self.next = None;
    }

    pub fn await_keyframe(&mut self) {
        self.next = None;
    }

    pub fn pop(&mut self, now: Instant) -> Option<Whole> {
        let jump = self.newest_keyframe();
        let frame = match jump {
            Some(frame) => Some((frame, true)),
            None => self
                .next
                .and_then(|next| self.frame_from(next))
                .map(|frame| (frame, false)),
        };
        let Some((frame, keyframe)) = frame else {
            self.notice_gap(now);
            return None;
        };
        self.stuck = None;
        self.steady = if keyframe { 0 } else { self.steady + 1 };
        if self.steady >= STEADY {
            self.asks = 0;
        }
        Some(self.take(&frame, keyframe))
    }

    fn patience(&self) -> Duration {
        ASK_AGAIN * (1 << self.asks.saturating_sub(1).min(MOST_DOUBLINGS))
    }

    pub fn wants_keyframe(&mut self, now: Instant) -> bool {
        let overdue = match (self.next, self.stuck) {
            (None, _) => true,
            (Some(_), Some(since)) => now.saturating_duration_since(since) >= PATIENCE,
            (Some(_), None) => false,
        };
        let recently = self
            .asked
            .is_some_and(|asked| now.saturating_duration_since(asked) < self.patience());
        if !overdue || recently {
            return false;
        }
        self.asked = Some(now);
        self.asks += 1;
        true
    }

    pub fn due(&self) -> Option<Instant> {
        let again = self.asked.map(|asked| asked + self.patience());
        match (self.next, self.stuck) {
            (None, _) => again,
            (Some(_), Some(since)) => Some((since + PATIENCE).max(again.unwrap_or(since))),
            (Some(_), None) => None,
        }
    }

    fn notice_gap(&mut self, now: Instant) {
        let Some(next) = self.next else {
            return;
        };
        let end = self.run_from(next);
        let gap = self
            .waiting
            .last_key_value()
            .is_some_and(|(last, _)| *last >= end);
        if gap {
            self.stuck.get_or_insert(now);
        } else {
            self.stuck = None;
        }
    }

    fn run_from(&self, first: u64) -> u64 {
        let mut end = first;
        for sequence in self.waiting.range(first..).map(|(sequence, _)| *sequence) {
            if sequence != end {
                break;
            }
            end += 1;
        }
        end
    }

    fn newest_keyframe(&self) -> Option<RangeInclusive<u64>> {
        self.openings.iter().rev().find_map(|opening| {
            let start = self.start_of(*opening)?;
            self.frame_from(start)
        })
    }

    fn start_of(&self, opening: u64) -> Option<u64> {
        let packet = self.waiting.get(&opening)?;
        let mut start = opening;
        while let Some(before) = start.checked_sub(1).and_then(|before| {
            let earlier = self.waiting.get(&before)?;
            (earlier.time == packet.time && !earlier.payload.is_empty()).then_some(before)
        }) {
            start = before;
        }
        let known = packet.codec == Codec::Vp8
            || detect_h264_nalu(&packet.payload, PARAMETERS)
            || self.next == Some(start)
            || start
                .checked_sub(1)
                .is_some_and(|before| self.waiting.contains_key(&before));
        known.then_some(start)
    }

    fn frame_from(&self, first: u64) -> Option<RangeInclusive<u64>> {
        let mut frame: Option<(u64, u64)> = None;
        for (expected, (sequence, packet)) in (first..).zip(self.waiting.range(first..)) {
            if *sequence != expected {
                return None;
            }
            if packet.payload.is_empty() {
                continue;
            }
            match frame {
                Some((start, time)) if time != packet.time => {
                    return Some(start..=sequence - 1);
                }
                Some(_) => {}
                None => frame = Some((*sequence, packet.time)),
            }
            if packet.marker
                && let Some((start, _)) = frame
            {
                return Some(start..=*sequence);
            }
        }
        None
    }

    fn take(&mut self, frame: &RangeInclusive<u64>, keyframe: bool) -> Whole {
        let after = frame.end() + 1;
        self.next = Some(after);
        let rest = self.waiting.split_off(&after);
        let done = std::mem::replace(&mut self.waiting, rest);
        self.openings = self.openings.split_off(&after);
        self.bytes = self
            .waiting
            .values()
            .map(|packet| packet.payload.len())
            .sum();
        let mut codec = Codec::H264;
        let mut data = Vec::new();
        let (mut h264, mut vp8) = (H264Depacketizer::default(), Vp8Depacketizer::default());
        let mut extra = CodecExtra::None;
        for (_, packet) in done.range(frame.clone()) {
            codec = packet.codec;
            self.turn = packet.turn.unwrap_or(self.turn);
            if packet.payload.is_empty() {
                continue;
            }
            let unpacked = match codec {
                Codec::H264 => h264.depacketize(&packet.payload, &mut data, &mut extra),
                Codec::Vp8 => vp8.depacketize(&packet.payload, &mut data, &mut extra),
            };
            if let Err(error) = unpacked {
                debug!(%error, "unreadable video packet");
            }
        }
        Whole {
            codec,
            turn: self.turn,
            keyframe,
            data,
        }
    }
}

fn opens_keyframe(packet: &Packet) -> bool {
    match packet.codec {
        Codec::H264 => {
            detect_h264_nalu(&packet.payload, PARAMETERS) || detect_h264_keyframe(&packet.payload)
        }
        Codec::Vp8 => detect_vp8_keyframe(&packet.payload),
    }
}

#[cfg(test)]
mod tests;
