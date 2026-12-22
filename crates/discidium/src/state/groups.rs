use discidium_core::model::UserId;
use rune::TextEdit;

use super::{GroupDialog, Screen, State};

pub const MOST_PEOPLE: usize = 9;

impl State {
    pub fn open_group(&mut self) {
        if let Some(client) = self.client_mut() {
            let mut query = TextEdit::new("");
            query.focused = true;
            client.group = Some(GroupDialog {
                query,
                chosen: Vec::new(),
            });
        }
    }

    pub fn close_group(&mut self) {
        if let Some(client) = self.client_mut() {
            client.group = None;
        }
    }

    pub fn group_field(&mut self) -> &mut TextEdit {
        match &mut self.screen {
            Screen::Client(client) => match &mut client.group {
                Some(group) => &mut group.query,
                None => &mut self.scratch,
            },
            Screen::Starting | Screen::Login(_) => &mut self.scratch,
        }
    }

    pub fn toggle_recipient(&mut self, user: UserId) {
        let Some(group) = self.client_mut().and_then(|client| client.group.as_mut()) else {
            return;
        };
        if group.chosen.contains(&user) {
            group.chosen.retain(|chosen| *chosen != user);
        } else if group.chosen.len() < MOST_PEOPLE {
            group.chosen.push(user);
        }
    }

    pub fn start_conversation(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(group) = client.group.take_if(|group| !group.chosen.is_empty()) else {
            return;
        };
        match group.chosen.as_slice() {
            [only] => client.session.open_dm(*only),
            _ => client.session.open_conversation(group.chosen),
        }
    }
}
