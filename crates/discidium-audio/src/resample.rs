pub struct Resampler<const C: usize> {
    from: u32,
    to: u32,
    phase: u32,
    history: [[f32; C]; 4],
}

impl<const C: usize> Resampler<C> {
    pub const fn new(from: u32, to: u32) -> Self {
        Self {
            from,
            to,
            phase: 0,
            history: [[0.0; C]; 4],
        }
    }

    const fn shift(&mut self, sample: [f32; C]) {
        let [_, b, c, d] = self.history;
        self.history = [b, c, d, sample];
    }

    fn at_phase(&self) -> [f32; C] {
        let t = self.phase as f32 / self.to as f32;
        let [before, start, end, after] = &self.history;
        std::array::from_fn(|channel| {
            let of = |frame: &[f32; C]| frame.get(channel).copied().unwrap_or_default();
            let (p0, p1, p2, p3) = (of(before), of(start), of(end), of(after));
            let a = 0.5f32.mul_add(p3 - p0, 1.5 * (p1 - p2));
            let b = 0.5f32.mul_add(-p3, 2.0f32.mul_add(p2, 2.5f32.mul_add(-p1, p0)));
            let c = 0.5 * (p2 - p0);
            a.mul_add(t, b).mul_add(t, c).mul_add(t, p1)
        })
    }

    pub fn feed(&mut self, sample: [f32; C], mut emit: impl FnMut([f32; C])) {
        self.shift(sample);
        while self.phase < self.to {
            emit(self.at_phase());
            self.phase += self.from;
        }
        self.phase -= self.to;
    }

    pub fn pull(&mut self, mut next: impl FnMut() -> [f32; C]) -> [f32; C] {
        while self.phase >= self.to {
            self.phase -= self.to;
            self.shift(next());
        }
        let sample = self.at_phase();
        self.phase += self.from;
        sample
    }
}

#[cfg(test)]
mod tests;
