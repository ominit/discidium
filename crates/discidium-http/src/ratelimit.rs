use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

#[derive(Default)]
pub struct Bucket {
    remaining: Option<u64>,
    reset_at: Option<Instant>,
}

impl Bucket {
    pub fn wait_time(&self, now: Instant) -> Option<Duration> {
        let reset_at = self.reset_at?;
        (self.remaining == Some(0) && reset_at > now).then(|| reset_at - now)
    }

    pub fn update(&mut self, remaining: Option<u64>, reset_after: Option<Duration>, now: Instant) {
        if let Some(remaining) = remaining {
            self.remaining = Some(remaining);
        }
        if let Some(reset_after) = reset_after {
            self.reset_at = Some(now + reset_after);
        }
    }
}

#[derive(Default)]
pub struct Limiter {
    buckets: Mutex<HashMap<String, Arc<tokio::sync::Mutex<Bucket>>>>,
    global_until: Mutex<Option<Instant>>,
}

impl Limiter {
    pub fn bucket(&self, route: String) -> Arc<tokio::sync::Mutex<Bucket>> {
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(buckets.entry(route).or_default())
    }

    pub fn global_wait(&self, now: Instant) -> Option<Duration> {
        let until = *self
            .global_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        until.filter(|&until| until > now).map(|until| until - now)
    }

    pub fn block_globally(&self, until: Instant) {
        let mut global = self
            .global_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *global = Some(global.map_or(until, |current| current.max(until)));
    }
}

pub fn seconds(value: f64) -> Option<Duration> {
    Duration::try_from_secs_f64(value).ok()
}

#[cfg(test)]
mod tests;
