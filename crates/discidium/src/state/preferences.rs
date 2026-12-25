use rune::{Drag, Phase};

use super::*;
use crate::settings::SIDEBAR_WIDTH;

const IDLE_CHOICES: [u64; 5] = [1, 5, 10, 15, 30];

impl State {
    pub fn change_settings(&mut self, change: impl FnOnce(&mut Settings)) {
        let before = self.settings.clone();
        change(&mut self.settings);
        if !self.settings.typing_button {
            self.settings.silent_typing = false;
        }
        let now = self.settings.clone();
        if now == before {
            return;
        }
        self.backend.settings.save(&now);
        if now.dnd_idle() != before.dnd_idle() {
            self.dnd_idle
                .update_settings(|settings| *settings = now.dnd_idle());
        }
        if now.dnd_idle != before.dnd_idle {
            self.restore_status();
        }
        if now.share_games != before.share_games {
            self.report_game();
        }
        if now.voice != before.voice {
            self.voice_settings_changed(&before.voice);
        }
        if let Some(client) = self.client() {
            client.load_reactors(now.who_reacted);
        }
        if now.clean_links {
            self.load_link_rules();
        }
    }

    pub fn cycle_idle_timeout(&mut self) {
        self.change_settings(|settings| {
            settings.idle_minutes = IDLE_CHOICES
                .into_iter()
                .find(|choice| *choice > settings.idle_minutes)
                .unwrap_or(IDLE_CHOICES[0]);
        });
    }

    pub(super) fn load_link_rules(&mut self) {
        if self.backend.replay.is_some() {
            return;
        }
        if let (Some(transport), Some(dir)) = (self.transport.clone(), &self.backend.data_dir) {
            self.links.load(
                transport,
                dir.join("link-rules.json"),
                &self.backend.runtime,
                self.inbox_tx.clone(),
                Arc::clone(&self.backend.wake),
            );
        }
    }

    pub fn resize_sidebar(&mut self, drag: &Drag, width: f32) {
        let width = (0..=u16::MAX).find(|points| f32::from(*points) >= width);
        match drag.phase {
            Phase::Down if drag.clicks == 2 => {
                self.change_settings(|settings| settings.sidebar_width = SIDEBAR_WIDTH);
            }
            Phase::Down => {}
            Phase::Move => self.resizing = width,
            Phase::Up => {
                let chosen = self.resizing.take().filter(|_| !drag.cancelled());
                if let Some(chosen) = chosen {
                    self.change_settings(|settings| settings.sidebar_width = chosen);
                }
            }
        }
    }

    pub fn toggle_silent_typing(&mut self) {
        self.change_settings(|settings| settings.silent_typing = !settings.silent_typing);
        if self.settings.silent_typing
            && let Some(client) = self.client()
            && let Some(channel) = client.channel
        {
            client.session.stop_typing(channel);
        }
    }

    pub(super) fn connected_sessions(&self) -> impl Iterator<Item = &Session> {
        self.everyone()
            .filter(|client| client.connection == ConnectionState::Connected)
            .map(|client| &client.session)
    }

    pub(super) fn report_presence(&self) {
        self.report_game();
        self.restore_status();
    }

    pub(super) fn report_game(&self) {
        let playing = self.games.playing().filter(|_| self.settings.share_games);
        for session in self.connected_sessions() {
            if let Err(error) = session.report_game(playing) {
                warn!(%error, "could not report the running game");
            }
        }
    }

    pub(super) fn restore_status(&self) {
        if self.settings.dnd_idle {
            return;
        }
        for session in self.connected_sessions() {
            let saved = session.cache().saved_status();
            let restored = session.update_presence(|presence| {
                presence.status = saved.unwrap_or(presence.status);
                presence.since = None;
                presence.afk = false;
            });
            if let Err(error) = restored {
                warn!(%error, "could not restore the status");
            }
        }
    }
}
