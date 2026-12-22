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
        self.report_game();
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
}
