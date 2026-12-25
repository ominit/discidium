use std::collections::VecDeque;

const HOP: usize = 480;
const REACH: usize = 240;
const COARSE: usize = 8;

pub struct Stretch {
    percent: u16,
    input: VecDeque<[f32; 2]>,
    tail: Vec<[f32; 2]>,
}

impl Stretch {
    pub const fn new(percent: u16) -> Self {
        Self {
            percent,
            input: VecDeque::new(),
            tail: Vec::new(),
        }
    }

    pub fn set(&mut self, percent: u16) {
        self.percent = percent;
        self.tail.clear();
    }

    pub fn clear(&mut self) {
        self.input.clear();
        self.tail.clear();
    }

    pub fn waiting(&self) -> usize {
        self.input.len()
    }

    pub fn push(&mut self, frames: &[[f32; 2]]) {
        self.input.extend(frames);
    }

    pub fn pull(&mut self, ending: bool) -> Option<Vec<[f32; 2]>> {
        if self.percent == 100 {
            if self.input.is_empty() || (!ending && self.input.len() < HOP) {
                return None;
            }
            let count = self.input.len().min(HOP);
            return Some(self.input.drain(..count).collect());
        }
        let needed = 2 * REACH + 2 * HOP;
        if self.input.len() < needed {
            if !ending || self.input.is_empty() {
                return None;
            }
            self.tail.clear();
            return Some(self.input.drain(..).collect());
        }
        let input = self.input.make_contiguous();
        let offset = if self.tail.is_empty() {
            0
        } else {
            best_match(input, &self.tail)
        };
        let chosen = input.get(offset..offset + 2 * HOP)?;
        let (start, next) = chosen.split_at(HOP);
        let mixed = if self.tail.is_empty() {
            start.to_vec()
        } else {
            self.tail
                .iter()
                .zip(start)
                .enumerate()
                .map(|(index, (old, new))| {
                    let share = index as f32 / HOP as f32;
                    let blend = |old: f32, new: f32| (new - old).mul_add(share, old);
                    let ([a, b], [c, d]) = (old, new);
                    [blend(*a, *c), blend(*b, *d)]
                })
                .collect()
        };
        self.tail = next.to_vec();
        let used = HOP * usize::from(self.percent) / 100;
        self.input.drain(..used.min(self.input.len()));
        Some(mixed)
    }
}

fn best_match(input: &[[f32; 2]], tail: &[[f32; 2]]) -> usize {
    let coarse = closest((0..2 * REACH).step_by(COARSE), input, tail, 4);
    let from = coarse.saturating_sub(COARSE);
    closest(from..(coarse + COARSE).min(2 * REACH), input, tail, 2)
}

fn closest(
    offsets: impl Iterator<Item = usize>,
    input: &[[f32; 2]],
    tail: &[[f32; 2]],
    step: usize,
) -> usize {
    let likeness = |offset: usize| {
        let candidate = input.get(offset..).unwrap_or_default();
        let (mut product, mut energy) = (0.0, f32::MIN_POSITIVE);
        for ([a, b], [c, d]) in tail.iter().zip(candidate).step_by(step) {
            let (old, new) = (a + b, c + d);
            product += old * new;
            energy += new * new;
        }
        product / energy.sqrt()
    };
    offsets
        .map(|offset| (offset, likeness(offset)))
        .max_by(|(_, a), (_, b)| a.total_cmp(b))
        .map_or(0, |(offset, _)| offset)
}

#[cfg(test)]
mod tests;
