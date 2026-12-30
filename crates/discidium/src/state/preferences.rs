use rune::{Drag, Phase};

use super::*;
use crate::settings::SIDEBAR_WIDTH;

impl State {
    pub fn change_settings(&mut self, change: impl FnOnce(&mut Settings)) {
        self.sync_windows();
        let mut now = self.settings.clone();
        change(&mut now);
        if !now.typing_button {
            now.silent_typing = false;
        }
        if now == self.settings {
            return;
        }
        self.backend.settings.save(&now);
        self.windows.publish(&now);
        self.apply_settings(now);
    }

    pub(super) fn apply_shared_settings(&mut self, mut now: Settings) {
        now.voice.muted = self.settings.voice.muted;
        now.voice.deafened = self.settings.voice.deafened;
        self.apply_settings(now);
    }

    fn apply_settings(&mut self, now: Settings) {
        let before = std::mem::replace(&mut self.settings, now);
        let now = &self.settings;
        if now.plugins != before.plugins {
            self.plugins.apply(&now.plugins);
            self.show_plugins_reactions();
        }
        if now.share_games != before.share_games {
            self.report_presence();
        }
        if now.voice != before.voice {
            self.voice_settings_changed(&before.voice);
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
        let playing = self.games.playing().filter(|_| self.settings.share_games);
        for session in self.connected_sessions() {
            if let Err(error) = session.report_presence(playing) {
                warn!(%error, "could not update the presence");
            }
        }
    }
}
