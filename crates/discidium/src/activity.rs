#[cfg(target_os = "linux")]
mod wayland;

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

#[derive(Clone, Default)]
pub struct Activity {
    system: Option<Arc<Mutex<Option<Instant>>>>,
}

impl Activity {
    pub fn system() -> Self {
        #[cfg(target_os = "linux")]
        {
            let idle_since = Arc::new(Mutex::new(None));
            if wayland::watch(Arc::clone(&idle_since)) {
                return Self {
                    system: Some(idle_since),
                };
            }
        }
        Self::default()
    }

    pub fn last_activity(
        &self,
        app_input: Option<Instant>,
        started: Instant,
        now: Instant,
    ) -> Instant {
        match &self.system {
            Some(idle_since) => (*idle_since.lock().unwrap_or_else(PoisonError::into_inner))
                .unwrap_or(now)
                .max(started),
            None => app_input.map_or(started, |at| at.max(started)),
        }
    }
}

#[cfg(test)]
mod tests;
