use std::collections::VecDeque;
use std::time::Duration;

use tokio::time::Instant;

pub struct Limiter {
    window: Duration,
    limit: usize,
    sent: VecDeque<Instant>,
}

impl Limiter {
    pub fn new(limit: usize, window: Duration) -> Self {
        Self {
            window,
            limit,
            sent: VecDeque::with_capacity(limit),
        }
    }

    pub fn delay(&mut self, now: Instant) -> Option<Duration> {
        while self
            .sent
            .front()
            .is_some_and(|&at| now.saturating_duration_since(at) >= self.window)
        {
            self.sent.pop_front();
        }
        if self.sent.len() < self.limit {
            return None;
        }
        let oldest = *self.sent.front()?;
        Some(
            self.window
                .saturating_sub(now.saturating_duration_since(oldest)),
        )
    }

    pub fn record(&mut self, now: Instant) {
        self.sent.push_back(now);
    }
}

#[cfg(test)]
mod tests;
