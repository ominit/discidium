use discidium_core::model::Status;

use super::*;
use crate::snapshot::ProfileView;
use crate::submenus::Submenus;

pub const MENU: &str = "user-menu";
pub const LONGEST_STATUS: usize = 128;

pub struct UserCard {
    pub profile: Option<ProfileView>,
    pub status_edit: Option<TextEdit>,
    pub submenus: Submenus,
}

impl State {
    pub fn close_user_card(&mut self) {
        if let Some(client) = self.client_mut() {
            client.user_card = None;
        }
    }

    pub fn toggle_user_card(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        if client.user_card.take().is_some() {
            return;
        }
        client.user_card = Some(UserCard {
            profile: None,
            status_edit: None,
            submenus: Submenus::new(MENU),
        });
        let me = client.session.cache().me().map(|me| me.id);
        if client.online()
            && let Some(me) = me
        {
            client.session.load_profile(me, None);
        }
        client.refresh();
    }

    pub fn step_out_of_user_card(&mut self) {
        if let Some(client) = self.client_mut() {
            client.dismiss_user_card();
        }
    }

    pub fn user_submenus(&mut self) -> Option<&mut Submenus> {
        let card = self.client_mut()?.user_card.as_mut()?;
        Some(&mut card.submenus)
    }

    pub fn edit_custom_status(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let current = client.session.cache().custom_status().map(str::to_owned);
        if let Some(card) = &mut client.user_card {
            let mut edit = TextEdit::new(current.unwrap_or_default());
            edit.set_caret(edit.text.len());
            edit.focused = true;
            card.status_edit = Some(edit);
        }
    }

    pub fn custom_status_field(&mut self) -> &mut TextEdit {
        let Self {
            screen, scratch, ..
        } = self;
        match screen {
            Screen::Client(client) => client
                .user_card
                .as_mut()
                .and_then(|card| card.status_edit.as_mut())
                .unwrap_or(scratch),
            Screen::Starting | Screen::Login(_) => scratch,
        }
    }

    pub fn cancel_custom_status(&mut self) {
        if let Some(client) = self.client_mut()
            && let Some(card) = &mut client.user_card
        {
            card.status_edit = None;
        }
    }

    pub fn save_custom_status(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let edit = client
            .user_card
            .as_mut()
            .and_then(|card| card.status_edit.take());
        if let Some(edit) = edit {
            self.change_custom_status(Some(edit.text.trim().to_owned()));
        }
    }

    pub fn clear_custom_status(&mut self) {
        self.cancel_custom_status();
        self.change_custom_status(None);
    }

    fn change_custom_status(&mut self, text: Option<String>) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let text = text.filter(|text| !text.is_empty());
        if text.as_deref() == client.session.cache().custom_status() {
            return;
        }
        client.session.set_custom_status(text);
        client.refresh();
        self.report_presence();
    }

    pub fn choose_status_plugin(&mut self, selected: Option<&str>) {
        let options: Vec<_> = self
            .plugins
            .status_options(&self.settings.plugins)
            .map(|entry| entry.id.clone())
            .collect();
        if !options.is_empty() {
            self.change_settings(|settings| {
                for id in options {
                    if let Some(plugin) = settings.plugins.get_mut(&id) {
                        plugin.status_paused = Some(id.as_str()) != selected;
                    }
                }
            });
        }
        self.close_user_card();
    }

    pub fn set_status(&mut self, status: Status, lasting: Option<Duration>) {
        self.choose_status_plugin(None);
        let Some(client) = self.client_mut() else {
            return;
        };
        let ends = lasting.map(|lasting| {
            unix_ms().saturating_add(u64::try_from(lasting.as_millis()).unwrap_or(u64::MAX))
        });
        if let Err(error) = client.session.set_status(status, ends) {
            warn!(%error, "could not change the status");
        }
        client.refresh();
    }

    pub(super) fn end_statuses(&self, tx: &mut Tx) -> bool {
        let now = unix_ms();
        let mut changed = false;
        for session in self.connected_sessions() {
            let Some(ends) = session.cache().status_ends_ms() else {
                continue;
            };
            if ends > now {
                tx.wake_after(Duration::from_millis(ends - now));
                continue;
            }
            changed = true;
            if self.plugins.status_setter().is_some() {
                session.save_chosen_status(Status::Online, None);
            } else if let Err(error) = session.set_status(Status::Online, None) {
                warn!(%error, "could not end the status");
            }
        }
        changed
    }
}

impl ClientScreen {
    pub(super) fn dismiss_user_card(&mut self) -> bool {
        let Some(card) = &mut self.user_card else {
            return false;
        };
        if !card.submenus.close_last() && card.status_edit.take().is_none() {
            self.user_card = None;
        }
        true
    }

    pub(super) fn is_undisturbed(&self) -> bool {
        self.session.presence().status == Status::Dnd
    }
}
