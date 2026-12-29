use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use discidium_core::model::Status;
use discidium_core::model::gateway::{Command, PresenceUpdate};
use discidium_core::{ClientEvent, ConnectionState, Decision, Middleware, Outbound};
use discidium_plugin::{About, Ask, Choice, Host, Kind, Moment, Plugin, Reach, Setting, Values};

const AFTER: &str = "after";
const PHONE: &str = "phone";
const CHECK_EVERY: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Active,
    Idle { since_unix_ms: u64 },
}

struct Running {
    host: Host,
    idle_after: Duration,
    push_while_idle: bool,
    phase: Phase,
    sent: Option<PresenceUpdate>,
}

impl Running {
    fn configure(&mut self, values: &Values) {
        let minutes = values.text(AFTER).parse().unwrap_or(1);
        self.idle_after = Duration::from_mins(minutes);
        self.push_while_idle = values.is_on(PHONE);
        self.sent = None;
    }

    fn presence(&self) -> PresenceUpdate {
        let (since, status, afk) = match self.phase {
            Phase::Active => (None, Status::Dnd, false),
            Phase::Idle { since_unix_ms } => {
                (Some(since_unix_ms), Status::Idle, self.push_while_idle)
            }
        };
        PresenceUpdate {
            since,
            activities: Vec::new(),
            status,
            afk,
        }
    }
}

pub struct DndIdle {
    about: About,
    running: Mutex<Option<Running>>,
}

impl Default for DndIdle {
    fn default() -> Self {
        let choice = |minutes: u8| Choice {
            value: minutes.to_string(),
            label: format!("{minutes} min"),
        };
        Self {
            about: About {
                name: "Do not disturb, idle when away".to_owned(),
                description: "Shows Do Not Disturb while you use your computer and Idle when you step away. Desktop notifications stay off either way.".to_owned(),
                author: None,
                version: None,
                reach: vec![Reach::Status, Reach::Notifications],
                settings: vec![
                    Setting {
                        key: AFTER.to_owned(),
                        label: "Go idle after".to_owned(),
                        kind: Kind::Choice {
                            default: "10".to_owned(),
                            options: [1, 5, 10, 15, 30].map(choice).into(),
                        },
                    },
                    Setting {
                        key: PHONE.to_owned(),
                        label: "Phone notifications while idle".to_owned(),
                        kind: Kind::Toggle { default: true },
                    },
                ],
            },
            running: Mutex::new(None),
        }
    }
}

impl DndIdle {
    fn running(&self) -> MutexGuard<'_, Option<Running>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Plugin for DndIdle {
    fn about(&self) -> &About {
        &self.about
    }

    fn start(&self, host: Host, values: &Values) {
        let mut running = Running {
            host,
            idle_after: Duration::ZERO,
            push_while_idle: true,
            phase: Phase::Active,
            sent: None,
        };
        running.configure(values);
        *self.running() = Some(running);
    }

    fn stop(&self) {
        let stopped = self.running().take();
        if let Some(stopped) = stopped {
            stopped.host.ask(Ask::RestoreStatus);
        }
    }

    fn configure(&self, values: &Values) {
        if let Some(running) = self.running().as_mut() {
            running.configure(values);
        }
    }

    fn event(&self, event: &ClientEvent) {
        if matches!(event, ClientEvent::Connection(ConnectionState::Connected))
            && let Some(running) = self.running().as_mut()
        {
            running.sent = None;
        }
    }

    fn tick(&self, moment: &Moment) -> Option<Duration> {
        let mut guard = self.running();
        let running = guard.as_mut()?;
        let quiet = moment.idle_for;
        running.phase = match running.phase {
            Phase::Active if quiet >= running.idle_after => {
                let quiet_ms = u64::try_from(quiet.as_millis()).unwrap_or(u64::MAX);
                Phase::Idle {
                    since_unix_ms: moment.unix_ms.saturating_sub(quiet_ms),
                }
            }
            Phase::Idle { .. } if quiet < running.idle_after => Phase::Active,
            phase @ (Phase::Active | Phase::Idle { .. }) => phase,
        };
        let presence = running.presence();
        if running.sent.as_ref() != Some(&presence) {
            running.sent = Some(presence);
            running.host.ask(Ask::SendPresence);
        }
        let wait = match running.phase {
            Phase::Active => running
                .idle_after
                .saturating_sub(quiet)
                .clamp(Duration::from_secs(1), CHECK_EVERY),
            Phase::Idle { .. } => Duration::from_secs(2),
        };
        drop(guard);
        Some(wait)
    }

    fn sets_status(&self) -> bool {
        true
    }

    fn silences_notifications(&self) -> bool {
        true
    }
}

impl Middleware for DndIdle {
    fn name(&self) -> &str {
        &self.about.name
    }

    fn outbound(&self, outbound: &mut Outbound) -> Decision {
        let wanted = self.running().as_ref().map(Running::presence);
        let Some(wanted) = wanted else {
            return Decision::Continue;
        };
        let presence = match outbound {
            Outbound::Gateway(Command::Identify(identify)) => {
                identify.presence.get_or_insert_with(|| wanted.clone())
            }
            Outbound::Gateway(Command::PresenceUpdate(presence)) => presence,
            Outbound::Gateway(_) | Outbound::Rest(_) => return Decision::Continue,
        };
        presence.status = wanted.status;
        presence.afk = wanted.afk;
        presence.since = wanted.since;
        Decision::Continue
    }
}

#[cfg(test)]
mod tests;
