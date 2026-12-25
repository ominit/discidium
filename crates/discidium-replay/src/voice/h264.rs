use super::card::{BLOCK, Card};

const START: [u8; 4] = [0, 0, 0, 1];
const SPS: u8 = 0x67;
const PPS: u8 = 0x68;
const KEY_SLICE: u8 = 0x65;
const SLICE: u8 = 0x41;
const RAW_IN_I: u32 = 25;
const RAW_IN_P: u32 = 30;

#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    partial: u8,
    used: u32,
}

impl Bits {
    fn bit(&mut self, on: bool) {
        self.partial = self.partial << 1 | u8::from(on);
        self.used += 1;
        if self.used == 8 {
            self.bytes.push(self.partial);
            (self.partial, self.used) = (0, 0);
        }
    }

    fn fixed(&mut self, value: u32, bits: u32) {
        for bit in (0..bits).rev() {
            self.bit(value >> bit & 1 == 1);
        }
    }

    fn coded(&mut self, value: u32) {
        let next = value + 1;
        let length = 32 - next.leading_zeros();
        self.fixed(0, length - 1);
        self.fixed(next, length);
    }

    fn align(&mut self) {
        while self.used != 0 {
            self.bit(false);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        self.bit(true);
        self.align();
        self.bytes
    }
}

fn unit(header: u8, payload: &[u8]) -> Vec<u8> {
    let mut unit = START.to_vec();
    unit.push(header);
    let mut zeros = 0;
    for byte in payload {
        if zeros >= 2 && *byte <= 3 {
            unit.push(3);
            zeros = 0;
        }
        zeros = if *byte == 0 { zeros + 1 } else { 0 };
        unit.push(*byte);
    }
    unit
}

fn count(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX - 1)
}

#[derive(Default)]
pub struct Encoder {
    before: Option<Card>,
    frame: u8,
    keyframes: u32,
}

impl Encoder {
    pub fn encode(&mut self, card: Card, keyframe: bool) -> (bool, Vec<u8>) {
        let same_size = self
            .before
            .take()
            .filter(|before| (before.width, before.height) == (card.width, card.height));
        let encoded = match same_size {
            Some(before) if !keyframe => {
                self.frame = self.frame.wrapping_add(1);
                (false, self.change(&before, &card))
            }
            Some(_) | None => {
                self.frame = 0;
                self.keyframes = (self.keyframes + 1) % 2;
                (true, self.start(&card))
            }
        };
        self.before = Some(card);
        encoded
    }

    fn start(&self, card: &Card) -> Vec<u8> {
        let mut size = Bits::default();
        size.fixed(0x42_E0_1F, 24);
        for value in [0, 4, 2, 1] {
            size.coded(value);
        }
        size.bit(false);
        size.coded(count(card.width / BLOCK - 1));
        size.coded(count(card.height / BLOCK - 1));
        size.fixed(0b1100, 4);

        let mut tools = Bits::default();
        tools.coded(0);
        tools.coded(0);
        tools.fixed(0, 2);
        for _ in 0..3 {
            tools.coded(0);
        }
        tools.fixed(0, 3);
        for _ in 0..3 {
            tools.coded(0);
        }
        tools.fixed(0b100, 3);

        let mut slice = Bits::default();
        for value in [0, 7, 0] {
            slice.coded(value);
        }
        slice.fixed(0, 8);
        slice.coded(self.keyframes);
        slice.fixed(0, 2);
        slice.coded(0);
        slice.coded(1);
        for (column, row) in blocks(card) {
            slice.coded(RAW_IN_I);
            slice.align();
            slice.bytes.extend(card.block(column, row));
        }
        [
            unit(SPS, &size.finish()),
            unit(PPS, &tools.finish()),
            unit(KEY_SLICE, &slice.finish()),
        ]
        .concat()
    }

    fn change(&self, before: &Card, card: &Card) -> Vec<u8> {
        let mut slice = Bits::default();
        for value in [0, 5, 0] {
            slice.coded(value);
        }
        slice.fixed(u32::from(self.frame), 8);
        slice.fixed(0, 3);
        slice.coded(0);
        slice.coded(1);
        let mut skipped = 0;
        for (column, row) in blocks(card) {
            let block = card.block(column, row);
            if block == before.block(column, row) {
                skipped += 1;
                continue;
            }
            slice.coded(skipped);
            skipped = 0;
            slice.coded(RAW_IN_P);
            slice.align();
            slice.bytes.extend(block);
        }
        if skipped > 0 {
            slice.coded(skipped);
        }
        unit(SLICE, &slice.finish())
    }
}

fn blocks(card: &Card) -> impl Iterator<Item = (usize, usize)> + use<> {
    let (columns, rows) = (card.width / BLOCK, card.height / BLOCK);
    (0..rows).flat_map(move |row| (0..columns).map(move |column| (column, row)))
}
