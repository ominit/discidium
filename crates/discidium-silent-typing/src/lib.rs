use std::sync::atomic::{AtomicBool, Ordering};

use discidium_core::http::Endpoint;
use discidium_core::{Decision, Middleware, Outbound};

pub struct SilentTyping {
    enabled: AtomicBool,
}

impl SilentTyping {
    pub const fn new(enabled: bool) -> Self {
        Self {
            enabled: AtomicBool::new(enabled),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }
}

impl Middleware for SilentTyping {
    fn name(&self) -> &str {
        "silent typing"
    }

    fn outbound(&self, outbound: &mut Outbound) -> Decision {
        match outbound {
            Outbound::Rest(Endpoint::TriggerTyping { .. }) if self.is_enabled() => Decision::Drop,
            Outbound::Rest(_) | Outbound::Gateway(_) => Decision::Continue,
        }
    }
}

#[cfg(test)]
mod tests;
