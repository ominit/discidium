use std::collections::BTreeSet;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use discidium_core::Session;
use discidium_core::http::{Endpoint, Method};
use discidium_game_activity::{Game, activity, find, os_key, parse_detectable, running_processes};
use serde_json::Value;
use tokio::runtime::Handle;
use tracing::debug;

use crate::state::{Inbox, Wake};

pub const SCAN_EVERY: Duration = Duration::from_secs(15);

pub struct Games {
    pub sharing: bool,
    detectable: Vec<Game>,
    playing: Option<(Game, u64)>,
    requested: bool,
    scanning: bool,
    last_scan: Option<Instant>,
}

impl Default for Games {
    fn default() -> Self {
        Self::new(true)
    }
}

impl Games {
    pub const fn new(sharing: bool) -> Self {
        Self {
            sharing,
            detectable: Vec::new(),
            playing: None,
            requested: false,
            scanning: false,
            last_scan: None,
        }
    }
}

impl Games {
    pub fn playing(&self) -> Option<&str> {
        self.playing.as_ref().map(|(game, _)| game.name.as_str())
    }

    pub fn fetch_detectable(
        &mut self,
        session: &Session,
        runtime: &Handle,
        inbox: Sender<Inbox>,
        wake: Wake,
    ) {
        if self.requested {
            return;
        }
        self.requested = true;
        let session = session.clone();
        runtime.spawn(async move {
            let endpoint = Endpoint::Raw {
                method: Method::Get,
                path: "/applications/detectable".to_owned(),
                body: None,
            };
            let games = match session.request(endpoint).await {
                Ok(response) => parse_detectable(&response.body, os_key()).unwrap_or_default(),
                Err(error) => {
                    debug!(%error, "no detectable games list");
                    return;
                }
            };
            if inbox.send(Inbox::Detectable(games)).is_ok() {
                wake();
            }
        });
    }

    pub fn detectable(&mut self, games: Vec<Game>) {
        self.detectable = games;
    }

    pub fn scan_if_due(
        &mut self,
        runtime: &Handle,
        inbox: &Sender<Inbox>,
        wake: &Wake,
        now: Instant,
    ) {
        if self.detectable.is_empty()
            || self.scanning
            || self
                .last_scan
                .is_some_and(|last| now.saturating_duration_since(last) < SCAN_EVERY)
        {
            return;
        }
        self.scanning = true;
        self.last_scan = Some(now);
        let inbox = inbox.clone();
        let wake = std::sync::Arc::clone(wake);
        runtime.spawn_blocking(move || {
            if inbox.send(Inbox::Processes(running_processes())).is_ok() {
                wake();
            }
        });
    }

    pub fn observe(&mut self, processes: &BTreeSet<String>, now_unix_ms: u64) -> bool {
        self.scanning = false;
        let found = find(&self.detectable, processes);
        let same = match (&self.playing, found) {
            (Some((current, _)), Some(found)) => current.application_id == found.application_id,
            (None, None) => true,
            (Some(_), None) | (None, Some(_)) => false,
        };
        if !same {
            self.playing = found.map(|game| (game.clone(), now_unix_ms));
        }
        !same
    }

    pub fn activities(&self) -> Vec<Value> {
        match &self.playing {
            Some((game, started)) if self.sharing => vec![activity(game, *started)],
            Some(_) | None => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests;
