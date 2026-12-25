use discidium_core::Picture;
use discidium_core::model::UserId;

use super::groups::MOST_PEOPLE;
use super::*;

pub struct GroupEdit {
    pub group: ChannelId,
    pub name: TextEdit,
    pub adding: Option<GroupDialog>,
}

impl State {
    pub fn open_group_edit(&mut self, group: ChannelId) {
        let Some(client) = self.client_mut() else {
            return;
        };
        client.context = None;
        let name = client
            .session
            .cache()
            .channel(group)
            .and_then(|channel| channel.name.clone())
            .unwrap_or_default();
        client.composer.focused = false;
        client.group_edit = Some(GroupEdit {
            group,
            name: TextEdit::new(name),
            adding: None,
        });
        let faces: Vec<String> = {
            let cache = client.session.cache();
            let group = cache.channel(group);
            let people = group
                .map(|group| cache.recipients(group))
                .unwrap_or_default();
            let faces = people
                .iter()
                .filter_map(|user| user.avatar_url(96))
                .collect();
            drop(cache);
            faces
        };
        for url in faces {
            self.images.request(&url, crate::images::AVATAR_PT);
        }
    }

    pub fn close_group_edit(&mut self) {
        if let Some(client) = self.client_mut() {
            client.group_edit = None;
            client.composer.focused = true;
        }
    }

    pub fn group_name(&mut self) -> &mut TextEdit {
        match &mut self.screen {
            Screen::Client(client) => match &mut client.group_edit {
                Some(edit) => &mut edit.name,
                None => &mut self.scratch,
            },
            Screen::Starting | Screen::Login(_) => &mut self.scratch,
        }
    }

    pub fn save_group_name(&mut self) {
        if let Some(client) = self.client()
            && let Some(edit) = &client.group_edit
        {
            let name = edit.name.text.trim();
            let known = client.session.cache();
            let before = known
                .channel(edit.group)
                .and_then(|channel| channel.name.clone())
                .unwrap_or_default();
            drop(known);
            if name != before {
                client.session.rename_group(edit.group, name);
            }
        }
    }

    pub(super) fn set_group_picture(&self, group: ChannelId, picture: Picture) {
        if let Some(client) = self.client() {
            client.session.set_group_picture(group, Some(&picture));
        }
    }

    pub fn remove_group_picture(&mut self, group: ChannelId) {
        if let Some(client) = self.client() {
            client.session.set_group_picture(group, None);
        }
    }

    pub fn start_adding(&mut self) {
        if let Some(edit) = self
            .client_mut()
            .and_then(|client| client.group_edit.as_mut())
        {
            let mut query = TextEdit::new("");
            query.focused = true;
            edit.adding = Some(GroupDialog {
                query,
                chosen: Vec::new(),
            });
        }
    }

    pub fn stop_adding(&mut self) {
        if let Some(edit) = self
            .client_mut()
            .and_then(|client| client.group_edit.as_mut())
        {
            edit.adding = None;
        }
    }

    pub fn adding_field(&mut self) -> &mut TextEdit {
        let adding = match &mut self.screen {
            Screen::Client(client) => client
                .group_edit
                .as_mut()
                .and_then(|edit| edit.adding.as_mut()),
            Screen::Starting | Screen::Login(_) => None,
        };
        match adding {
            Some(adding) => &mut adding.query,
            None => &mut self.scratch,
        }
    }

    pub fn toggle_adding(&mut self, user: UserId) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(edit) = &mut client.group_edit else {
            return;
        };
        let cache = client.session.cache();
        let people = cache
            .channel(edit.group)
            .map_or(0, |group| cache.recipients(group).len());
        drop(cache);
        if let Some(adding) = &mut edit.adding {
            if adding.chosen.contains(&user) {
                adding.chosen.retain(|chosen| *chosen != user);
            } else if people + adding.chosen.len() < MOST_PEOPLE {
                adding.chosen.push(user);
            }
        }
    }

    pub fn add_to_group(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        if let Some(edit) = &mut client.group_edit
            && let Some(adding) = edit.adding.take_if(|adding| !adding.chosen.is_empty())
        {
            client.session.add_to_group(edit.group, adding.chosen);
        }
    }

    pub fn ask_in_group(&mut self, asked: Confirm) {
        if let Some(client) = self.client_mut() {
            client.confirm = Some(asked);
        }
    }
}
