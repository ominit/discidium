pub const BLOCK: usize = 16;
const HALF: usize = BLOCK / 2;
const SQUARE: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub width: usize,
    pub height: usize,
    pub luma: Vec<u8>,
    pub blue: Vec<u8>,
    pub red: Vec<u8>,
}

fn bounce(tick: usize, room: usize) -> usize {
    if room == 0 {
        return 0;
    }
    let place = tick % (2 * room);
    place.min(2 * room - place)
}

fn shade(value: usize) -> u8 {
    u8::try_from(value).unwrap_or(u8::MAX)
}

impl Card {
    pub fn draw(columns: usize, rows: usize, tick: u16) -> Self {
        let (width, height) = (columns * BLOCK, rows * BLOCK);
        let step = usize::from(tick);
        let left = bounce(step, columns.saturating_sub(SQUARE));
        let top = 1 + bounce(step / 2, rows.saturating_sub(SQUARE + 1));
        let inside = |column: usize, row: usize| {
            (left..left + SQUARE).contains(&column) && (top..top + SQUARE).contains(&row)
        };
        let luma = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        let luma = luma.map(|(x, y)| {
            let (column, row) = (x / BLOCK, y / BLOCK);
            if (column, row) == (0, 0) {
                if tick >> y & 1 == 1 { 235 } else { 16 }
            } else if inside(column, row) {
                210
            } else {
                shade(40 + 90 * (column + row) / (columns + rows))
            }
        });
        let chroma = |square: u8, field: u8| -> Vec<u8> {
            let places = (0..height / 2).flat_map(|y| (0..width / 2).map(move |x| (x, y)));
            places
                .map(|(x, y)| (x / HALF, y / HALF))
                .map(|(column, row)| match (column, row) {
                    (0, 0) => 128,
                    _ if inside(column, row) => square,
                    _ => field,
                })
                .collect()
        };
        Self {
            width,
            height,
            luma: luma.collect(),
            blue: chroma(90, 160),
            red: chroma(180, 110),
        }
    }

    pub fn tick(luma: &[u8], stride: usize) -> u16 {
        luma.chunks(stride.max(1))
            .take(BLOCK)
            .filter_map(|row| row.first())
            .rev()
            .fold(0, |tick, bar| tick << 1 | u16::from(*bar > 128))
    }

    pub fn block(&self, column: usize, row: usize) -> Vec<u8> {
        let cut = |plane: &[u8], size: usize, stride: usize| -> Vec<u8> {
            plane
                .chunks(stride)
                .skip(row * size)
                .take(size)
                .flat_map(|line| line.iter().skip(column * size).take(size).copied())
                .collect()
        };
        let mut block = cut(&self.luma, BLOCK, self.width);
        block.extend(cut(&self.blue, HALF, self.width / 2));
        block.extend(cut(&self.red, HALF, self.width / 2));
        block
    }
}
