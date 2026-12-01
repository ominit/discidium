use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use discidium_core::model::Status;
use discidium_core::model::gateway::{Command, PresenceUpdate};
use discidium_core::{Decision, Middleware, Outbound};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub enabled: bool,
    pub idle_after: Duration,
    pub push_while_idle: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            idle_after: Duration::from_mins(10),
            push_while_idle: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Active,
    Idle { since_unix_ms: u64 },
}

struct Inner {
    settings: Settings,
    phase: Phase,
    sent: Option<PresenceUpdate>,
}

pub struct DndIdle {
    inner: Mutex<Inner>,
}

impl DndIdle {
    pub const fn new(settings: Settings) -> Self {
        Self {
            inner: Mutex::new(Inner {
                settings,
                phase: Phase::Active,
                sent: None,
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn settings(&self) -> Settings {
        self.lock().settings
    }

    pub fn update_settings(&self, change: impl FnOnce(&mut Settings)) {
        let mut inner = self.lock();
        change(&mut inner.settings);
        inner.sent = None;
    }

    pub fn suppresses_notifications(&self) -> bool {
        self.lock().settings.enabled
    }

    pub fn tick(
        &self,
        now: Instant,
        last_activity: Instant,
        now_unix_ms: u64,
    ) -> Option<PresenceUpdate> {
        let mut inner = self.lock();
        if !inner.settings.enabled {
            return None;
        }
        let quiet = now.saturating_duration_since(last_activity);
        inner.phase = match inner.phase {
            Phase::Active if quiet >= inner.settings.idle_after => {
                let since = u64::try_from(quiet.as_millis()).unwrap_or(u64::MAX);
                Phase::Idle {
                    since_unix_ms: now_unix_ms.saturating_sub(since),
                }
            }
            Phase::Idle { .. } if quiet < inner.settings.idle_after => Phase::Active,
            phase @ (Phase::Active | Phase::Idle { .. }) => phase,
        };
        let presence = presence_for(inner.phase, inner.settings);
        if inner.sent.as_ref() == Some(&presence) {
            return None;
        }
        inner.sent = Some(presence.clone());
        drop(inner);
        Some(presence)
    }

    pub fn reset_sent(&self) {
        self.lock().sent = None;
    }

    fn current(&self) -> Option<PresenceUpdate> {
        let inner = self.lock();
        inner
            .settings
            .enabled
            .then(|| presence_for(inner.phase, inner.settings))
    }
}

fn presence_for(phase: Phase, settings: Settings) -> PresenceUpdate {
    match phase {
        Phase::Active => PresenceUpdate {
            since: None,
            activities: Vec::new(),
            status: Status::Dnd,
            afk: false,
        },
        Phase::Idle { since_unix_ms } => PresenceUpdate {
            since: Some(since_unix_ms),
            activities: Vec::new(),
            status: Status::Idle,
            afk: settings.push_while_idle,
        },
    }
}

impl Middleware for DndIdle {
    fn name(&self) -> &str {
        "dnd idle"
    }

    fn outbound(&self, outbound: &mut Outbound) -> Decision {
        let Some(wanted) = self.current() else {
            return Decision::Continue;
        };
        match outbound {
            Outbound::Gateway(Command::Identify(identify)) => {
                if let Some(presence) = &mut identify.presence {
                    presence.status = wanted.status;
                    presence.afk = wanted.afk;
                    presence.since = wanted.since;
                } else {
                    identify.presence = Some(wanted);
                }
            }
            Outbound::Gateway(Command::PresenceUpdate(presence)) => {
                presence.status = wanted.status;
                presence.afk = wanted.afk;
                presence.since = wanted.since;
            }
            Outbound::Gateway(_) | Outbound::Rest(_) => {}
        }
        Decision::Continue
    }
}

#[cfg(test)]
mod tests;
