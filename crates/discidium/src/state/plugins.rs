use super::*;

impl State {
    pub fn toggle_status_menu(&mut self) {
        if let Some(client) = self.client_mut() {
            client.status_menu = !client.status_menu;
        }
    }

    pub fn set_status(&mut self, status: discidium_core::model::Status) {
        let Some(client) = self.client_mut() else {
            return;
        };
        client.status_menu = false;
        if let Err(error) = client
            .session
            .update_presence(|presence| presence.status = status)
        {
            warn!(%error, "could not change the status");
        }
    }

    pub fn toggle_silent_typing(&mut self) {
        self.silent_typing
            .set_enabled(!self.silent_typing.is_enabled());
        self.save_settings();
    }

    pub fn toggle_platform_indicators(&mut self) {
        self.platform_indicators = !self.platform_indicators;
        self.save_settings();
    }

    pub fn toggle_game_activity(&mut self) {
        self.games.sharing = !self.games.sharing;
        self.save_settings();
        self.push_activities();
    }

    pub(super) fn push_activities(&mut self) {
        let activities = self.games.activities();
        if let Some(client) = self.client()
            && let Err(error) = client
                .session
                .update_presence(|presence| presence.activities = activities)
        {
            warn!(%error, "could not update the game activity");
        }
    }

    pub fn toggle_dnd_idle(&mut self) {
        self.dnd_idle
            .update_settings(|settings| settings.enabled = !settings.enabled);
        self.save_settings();
    }

    pub fn toggle_idle_pushes(&mut self) {
        self.dnd_idle
            .update_settings(|settings| settings.push_while_idle = !settings.push_while_idle);
        self.save_settings();
    }

    pub fn cycle_idle_timeout(&mut self) {
        self.dnd_idle.update_settings(|settings| {
            let minutes = settings.idle_after.as_secs() / 60;
            let next = IDLE_CHOICES
                .iter()
                .copied()
                .find(|choice| *choice > minutes)
                .unwrap_or(IDLE_CHOICES[0]);
            settings.idle_after = Duration::from_mins(next);
        });
        self.save_settings();
    }

    pub(super) fn save_settings(&self) {
        let dnd = self.dnd_idle.settings();
        self.backend.settings.save(&Settings {
            silent_typing: self.silent_typing.is_enabled(),
            platform_indicators: self.platform_indicators,
            share_games: self.games.sharing,
            dnd_idle: dnd.enabled,
            idle_minutes: dnd.idle_after.as_secs() / 60,
            push_while_idle: dnd.push_while_idle,
        });
    }
}
