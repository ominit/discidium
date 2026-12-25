use std::collections::BTreeMap;

use super::{ClientId, H264, H264_RTX, VP8, VP8_RTX};

const HOLD_EVERY: u32 = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Trouble {
    pub drop_every: Option<u32>,
    pub drop_repairs: bool,
    pub shuffle: bool,
}

#[derive(Default)]
pub struct Line {
    pub trouble: Trouble,
    passed: u32,
    held: BTreeMap<ClientId, Vec<u8>>,
}

enum Kind {
    Video,
    Repair,
    Other,
}

fn kind(packet: &[u8]) -> Kind {
    match packet {
        [first, payload, ..] if first >> 6 == 2 => match payload & 0x7F {
            H264 | VP8 => Kind::Video,
            H264_RTX | VP8_RTX => Kind::Repair,
            _ => Kind::Other,
        },
        _ => Kind::Other,
    }
}

impl Line {
    pub fn carry(&mut self, to: ClientId, packet: Vec<u8>) -> Vec<Vec<u8>> {
        let trouble = self.trouble;
        match kind(&packet) {
            Kind::Other => return vec![packet],
            Kind::Repair if trouble.drop_repairs => return Vec::new(),
            Kind::Repair => return vec![packet],
            Kind::Video => self.passed = self.passed.wrapping_add(1),
        }
        let every = |count: u32| self.passed.is_multiple_of(count);
        if trouble.drop_every.is_some_and(every) {
            return Vec::new();
        }
        if trouble.shuffle && every(HOLD_EVERY) {
            return self.held.insert(to, packet).into_iter().collect();
        }
        std::iter::once(packet)
            .chain(self.held.remove(&to))
            .collect()
    }
}
