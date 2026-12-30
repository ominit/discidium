use std::time::Duration;

use discidium_core::{ConnectionState, SessionId};
use discidium_plugin::music::{Command, Controls, Track};
use rune::Tx;

use crate::plugins::Plugins;
use crate::snapshot;
use crate::state::{Screen, State, unix_ms};

#[derive(Default)]
pub struct Player {
    generation: u64,
    seen: Option<(SessionId, u64)>,
    pub track: Option<snapshot::Playing>,
    pub hovered: bool,
    second: u64,
}

impl Player {
    fn current(&self) -> Option<Track<'_>> {
        let song = self.track.as_ref()?;
        let duration_ms = song
            .since_ms
            .zip(song.until_ms)
            .and_then(|(start, end)| end.checked_sub(start))
            .filter(|&ms| ms > 0);
        Some(Track {
            source: &song.name,
            title: song.detail.as_deref()?,
            artist: song.state.as_deref(),
            url: song.track.as_deref(),
            duration_ms,
        })
    }

    pub fn controls(&self, plugins: &Plugins) -> Option<(Target, Controls)> {
        let track = self.current()?;
        plugins.players().find_map(|(run, provider)| {
            let controls = provider.controls(track)?;
            Some((
                Target {
                    run,
                    generation: self.generation,
                },
                controls,
            ))
        })
    }

    pub fn clear(&mut self) {
        self.seen = None;
        self.track = None;
        self.hovered = false;
    }

    pub fn poll(&mut self, enabled: bool, screen: &Screen, tx: &mut Tx) -> bool {
        let client = match screen {
            Screen::Client(client)
                if enabled && client.connection == ConnectionState::Connected =>
            {
                client
            }
            Screen::Starting | Screen::Login(_) | Screen::Client(_) => {
                let changed = self.track.is_some();
                self.clear();
                return changed;
            }
        };
        let mut changed = false;
        let now = unix_ms();
        {
            let cache = client.session.cache();
            let key = (client.session.id(), cache.own_activity_version());
            if self.seen != Some(key) {
                self.seen = Some(key);
                let track = snapshot::listening(&cache)
                    .filter(|song| song.until_ms.is_none_or(|end| now < end));
                drop(cache);
                if track != self.track {
                    self.generation = self.generation.wrapping_add(1);
                    self.track = track;
                    changed = true;
                }
            }
        }
        let Some(song) = &self.track else {
            self.hovered = false;
            return changed;
        };
        if let Some(end) = song.until_ms {
            if now >= end {
                self.track = None;
                self.hovered = false;
                return true;
            }
            let mut next = end - now;
            if let Some(start) = song.since_ms.filter(|&start| start < end) {
                let elapsed = now.saturating_sub(start);
                next = next.min(1000 - elapsed % 1000);
                changed |= self.second != elapsed / 1000;
                self.second = elapsed / 1000;
            }
            tx.wake_after(Duration::from_millis(next));
        }
        changed
    }
}

#[derive(Clone, Copy)]
pub struct Target {
    run: u64,
    generation: u64,
}

impl Target {
    pub fn send(self, s: &State, command: Command) {
        if self.generation != s.music.generation || !s.settings.show_music {
            return;
        }
        if let Some(track) = s.music.current()
            && let Some((_, provider)) = s.plugins.players().find(|(run, _)| *run == self.run)
            && let Some(controls) = provider.controls(track)
            && controls.allows(command, track)
        {
            provider.send(track, command);
        }
    }
}
