use super::*;

impl State {
    pub fn close_status_menu(&mut self) {
        if let Some(client) = self.client_mut() {
            client.status_menu = false;
        }
    }

    pub fn toggle_status_menu(&mut self) {
        if let Some(client) = self.client_mut() {
            client.status_menu = !client.status_menu;
            let current = client
                .session
                .cache()
                .custom_status()
                .unwrap_or_default()
                .to_owned();
            client.status_field = TextEdit::new(current);
        }
    }

    pub fn status_field(&mut self) -> &mut TextEdit {
        match &mut self.screen {
            Screen::Client(client) => &mut client.status_field,
            Screen::Starting | Screen::Login(_) => &mut self.scratch,
        }
    }

    pub fn save_custom_status(&mut self, clear: bool) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let text = (!clear).then(|| client.status_field.text.trim().to_owned());
        client.status_menu = false;
        client.session.set_custom_status(text);
        client.refresh();
        self.push_activities();
    }

    pub fn set_status(&mut self, status: discidium_core::model::Status) {
        let Some(client) = self.client_mut() else {
            return;
        };
        client.status_menu = false;
        if let Err(error) = client.session.set_status(status) {
            warn!(%error, "could not change the status");
        }
        client.refresh();
    }

    pub fn toggle_silent_typing(&mut self) {
        self.silent_typing
            .set_enabled(!self.silent_typing.is_enabled());
        self.save_settings();
    }

    pub fn toggle_members(&mut self) {
        self.show_members = !self.show_members;
        self.save_settings();
    }

    pub fn toggle_compact(&mut self) {
        self.compact = !self.compact;
        self.save_settings();
    }

    pub fn toggle_desktop_notifications(&mut self) {
        self.desktop_notifications = !self.desktop_notifications;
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
        let games = self.games.activities();
        let plugin_sets_status = self.dnd_idle.settings().enabled;
        for client in self.client().into_iter().chain(self.other_accounts()) {
            if client.connection != ConnectionState::Connected {
                continue;
            }
            let custom =
                client.session.cache().custom_status().map(
                    |text| serde_json::json!({"type": 4, "name": "Custom Status", "state": text}),
                );
            let activities: Vec<serde_json::Value> =
                custom.into_iter().chain(games.iter().cloned()).collect();
            let saved = client.session.cache().saved_status();
            if let Err(error) = client.session.update_presence(|presence| {
                presence.activities = activities;
                if !plugin_sets_status {
                    presence.status = saved.unwrap_or(presence.status);
                    presence.since = None;
                    presence.afk = false;
                }
            }) {
                warn!(%error, "could not update the activities");
            }
        }
    }

    pub fn toggle_dnd_idle(&mut self) {
        self.dnd_idle
            .update_settings(|settings| settings.enabled = !settings.enabled);
        self.save_settings();
        self.push_activities();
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
            compact: self.compact,
            desktop_notifications: self.desktop_notifications,
            show_members: self.show_members,
        });
    }
}
