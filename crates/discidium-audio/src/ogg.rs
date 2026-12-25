const LARGEST_PAGE: usize = 255;
const FIRST: u8 = 2;
const LAST: u8 = 4;
const CHECKSUM_AT: usize = 22;

pub struct OggOpus {
    file: Vec<u8>,
    serial: u32,
    page: u32,
    lacing: Vec<u8>,
    body: Vec<u8>,
    played: u64,
}

fn checksum(page: &[u8]) -> u32 {
    page.iter().fold(0, |sum, byte| {
        (0..8).fold(sum ^ (u32::from(*byte) << 24), |sum: u32, _| {
            (sum << 1) ^ if sum >> 31 == 1 { 0x04c1_1db7 } else { 0 }
        })
    })
}

impl OggOpus {
    pub fn new(serial: u32, skipped: u16, rate: u32) -> Self {
        let mut writer = Self {
            file: Vec::new(),
            serial,
            page: 0,
            lacing: Vec::new(),
            body: Vec::new(),
            played: 0,
        };
        let mut head = b"OpusHead\x01\x01".to_vec();
        head.extend(skipped.to_le_bytes());
        head.extend(rate.to_le_bytes());
        head.extend([0, 0, 0]);
        writer.lace(&head);
        writer.end_page(FIRST, 0);
        let mut tags = b"OpusTags".to_vec();
        tags.extend(0u32.to_le_bytes());
        tags.extend(0u32.to_le_bytes());
        writer.lace(&tags);
        writer.end_page(0, 0);
        writer
    }

    pub fn push(&mut self, packet: &[u8], samples: u64) {
        if self.lacing.len() + packet.len() / 255 + 1 > LARGEST_PAGE {
            self.end_page(0, self.played);
        }
        self.lace(packet);
        self.played += samples;
    }

    pub fn finish(mut self, played: u64) -> Vec<u8> {
        self.end_page(LAST, played);
        self.file
    }

    fn lace(&mut self, packet: &[u8]) {
        let mut left = packet.len();
        while let Some(rest) = left.checked_sub(255) {
            self.lacing.push(255);
            left = rest;
        }
        self.lacing.push(u8::try_from(left).unwrap_or(u8::MAX));
        self.body.extend(packet);
    }

    fn end_page(&mut self, kind: u8, played: u64) {
        let mut page = b"OggS\0".to_vec();
        page.push(kind);
        page.extend(played.to_le_bytes());
        page.extend(self.serial.to_le_bytes());
        page.extend(self.page.to_le_bytes());
        page.extend([0; 4]);
        page.push(u8::try_from(self.lacing.len()).unwrap_or(u8::MAX));
        page.append(&mut self.lacing);
        page.append(&mut self.body);
        let sum = checksum(&page).to_le_bytes();
        if let Some(field) = page.get_mut(CHECKSUM_AT..CHECKSUM_AT + 4) {
            field.copy_from_slice(&sum);
        }
        self.file.append(&mut page);
        self.page += 1;
    }
}

#[cfg(test)]
mod tests;
