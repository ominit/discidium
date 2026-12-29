use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use discidium_core::net::Transport;
use discidium_core::{Game, game_list};
use tokio::runtime::Handle;
use tracing::debug;

use crate::state::{Inbox, Wake};

pub const SCAN_EVERY: Duration = Duration::from_secs(15);

#[derive(Default)]
pub struct Games {
    known: Arc<Vec<Game>>,
    playing: Option<(Game, u64)>,
    requested: bool,
    scanning: bool,
    last_scan: Option<Instant>,
}

pub struct ListSource {
    pub transport: Transport,
    pub url: String,
    pub file: Option<PathBuf>,
}

impl Games {
    pub fn playing(&self) -> Option<(&Game, u64)> {
        self.playing.as_ref().map(|(game, since)| (game, *since))
    }

    pub fn load_list(
        &mut self,
        source: impl FnOnce() -> Option<ListSource>,
        runtime: &Handle,
        inbox: Sender<Inbox>,
        wake: Wake,
    ) {
        if self.requested {
            return;
        }
        self.requested = true;
        let Some(source) = source() else {
            return;
        };
        runtime.spawn(async move {
            match game_list(&source.transport, &source.url, source.file.as_deref()).await {
                Ok(games) => {
                    if inbox.send(Inbox::GameList(games)).is_ok() {
                        wake();
                    }
                }
                Err(error) => debug!(%error, "no game list"),
            }
        });
    }

    pub fn list_loaded(&mut self, games: Vec<Game>) {
        self.known = Arc::new(games);
    }

    pub fn scan_if_due(
        &mut self,
        detect: fn(&[Game]) -> Option<Game>,
        runtime: &Handle,
        inbox: &Sender<Inbox>,
        wake: &Wake,
        now: Instant,
    ) {
        if self.known.is_empty()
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
        let wake = Arc::clone(wake);
        let known = Arc::clone(&self.known);
        runtime.spawn_blocking(move || {
            if inbox.send(Inbox::RunningGame(detect(&known))).is_ok() {
                wake();
            }
        });
    }

    pub fn observe(&mut self, running: Option<Game>, now_unix_ms: u64) -> bool {
        self.scanning = false;
        let current = self
            .playing
            .as_ref()
            .map(|(game, _)| game.application_id.as_str());
        if current == running.as_ref().map(|game| game.application_id.as_str()) {
            return false;
        }
        self.playing = running.map(|game| (game, now_unix_ms));
        true
    }
}

#[cfg(test)]
mod tests;
