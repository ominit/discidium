use std::sync::atomic::{AtomicU64, Ordering};

use discidium_gateway::{AppSession, Attention};
use tokio::sync::watch;

use crate::identity::random_uuid;

const EXPIRES_AFTER_MS: u64 = 30 * 60 * 1000;

pub struct Liveness {
    attention: watch::Sender<Attention>,
    last_used_ms: AtomicU64,
}

impl Default for Liveness {
    fn default() -> Self {
        Self {
            attention: watch::Sender::new(Attention::default()),
            last_used_ms: AtomicU64::new(0),
        }
    }
}

impl Liveness {
    pub fn set_focused(&self, focused: bool, now_ms: u64) {
        self.attention.send_if_modified(|attention| {
            let changed = attention.active != focused;
            attention.active = focused;
            changed
        });
        self.touch(now_ms);
    }

    pub fn touch(&self, now_ms: u64) {
        if !self.attention.borrow().active {
            return;
        }
        let expired = self.expired(now_ms);
        self.last_used_ms.store(now_ms, Ordering::Relaxed);
        self.attention.send_if_modified(|attention| {
            if attention.session.is_some() && !expired {
                return false;
            }
            attention.session = Some(AppSession {
                id: random_uuid(),
                started_ms: now_ms,
            });
            true
        });
    }

    fn expired(&self, now_ms: u64) -> bool {
        now_ms.saturating_sub(self.last_used_ms.load(Ordering::Relaxed)) >= EXPIRES_AFTER_MS
    }

    pub fn session_id(&self, now_ms: u64) -> Option<String> {
        if self.expired(now_ms) {
            return None;
        }
        let attention = self.attention.borrow();
        attention.session.as_ref().map(|session| session.id.clone())
    }

    pub fn app_state(&self) -> &'static str {
        if self.attention.borrow().active {
            "focused"
        } else {
            "unfocused"
        }
    }

    pub(crate) fn subscribe(&self) -> watch::Receiver<Attention> {
        self.attention.subscribe()
    }
}

#[cfg(test)]
mod tests;
