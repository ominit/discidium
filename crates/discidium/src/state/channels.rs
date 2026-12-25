use discidium_core::ChannelMove;
use discidium_core::http::{NewChannel, ServerRequest};
use discidium_core::model::{
    Channel, ChannelId, ChannelKind, GuildId, Overwrite, Permissions, UserId,
};
use rune::TextEdit;
use serde_json::{Map, Value, json};

use super::password_login::focused;
use super::servers::{Dialog, Page, written};
use super::{ClientScreen, Confirm, State};

pub const MEMBER: u8 = 1;
pub const ROLE: u8 = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelTab {
    Overview,
    Permissions,
}

pub struct NewChannelDialog {
    pub guild: GuildId,
    pub parent: Option<ChannelId>,
    pub kind: ChannelKind,
    pub name: TextEdit,
    pub private: bool,
}

pub struct ChannelEditor {
    pub channel: ChannelId,
    pub name: TextEdit,
    pub topic: TextEdit,
    pub slow_mode: u32,
    pub age_restricted: bool,
    pub parent: Option<ChannelId>,
    pub overwrite: Option<Overwrite>,
    pub adding: bool,
    pub search: TextEdit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stance {
    Deny,
    Inherit,
    Allow,
}

pub fn stance(overwrite: &Overwrite, bit: Permissions) -> Stance {
    if overwrite.allow.contains(bit) {
        Stance::Allow
    } else if overwrite.deny.contains(bit) {
        Stance::Deny
    } else {
        Stance::Inherit
    }
}

pub const fn has_topic(kind: ChannelKind) -> bool {
    matches!(
        kind,
        ChannelKind::Text
            | ChannelKind::Announcement
            | ChannelKind::Forum
            | ChannelKind::Media
            | ChannelKind::Stage
    )
}

impl ChannelEditor {
    fn new(channel: &Channel) -> Self {
        Self {
            channel: channel.id,
            name: TextEdit::new(channel.name.clone().unwrap_or_default()),
            topic: TextEdit::new(channel.topic.clone().unwrap_or_default()),
            slow_mode: channel.rate_limit_per_user.unwrap_or_default(),
            age_restricted: channel.nsfw,
            parent: channel.parent_id,
            overwrite: None,
            adding: false,
            search: TextEdit::new(""),
        }
    }

    pub fn changes(&self, channel: &Channel) -> Map<String, Value> {
        let mut changes = Map::new();
        if let Some(name) = written(&self.name)
            && channel.name.as_deref() != Some(name.as_str())
        {
            changes.insert("name".to_owned(), json!(name));
        }
        if channel.kind == ChannelKind::Category {
            return changes;
        }
        let topic = self.topic.text.trim();
        if has_topic(channel.kind) && channel.topic.as_deref().unwrap_or_default() != topic {
            changes.insert("topic".to_owned(), json!(topic));
        }
        if channel.rate_limit_per_user.unwrap_or_default() != self.slow_mode {
            changes.insert("rate_limit_per_user".to_owned(), json!(self.slow_mode));
        }
        if channel.nsfw != self.age_restricted {
            changes.insert("nsfw".to_owned(), json!(self.age_restricted));
        }
        if channel.parent_id != self.parent {
            changes.insert("parent_id".to_owned(), json!(self.parent));
        }
        changes
    }
}

fn hidden_from_others(guild: GuildId, me: Option<UserId>, kind: ChannelKind) -> Vec<Overwrite> {
    let mut hidden = Permissions::VIEW_CHANNEL.0;
    if matches!(kind, ChannelKind::Voice | ChannelKind::Stage) {
        hidden |= Permissions::CONNECT.0;
    }
    let hidden = Permissions(hidden);
    let everyone = Overwrite {
        id: guild.cast(),
        kind: ROLE,
        allow: Permissions::NONE,
        deny: hidden,
    };
    let mine = me.map(|me| Overwrite {
        id: me.cast(),
        kind: MEMBER,
        allow: hidden,
        deny: Permissions::NONE,
    });
    std::iter::once(everyone).chain(mine).collect()
}

impl State {
    pub fn new_channel(&mut self, guild: GuildId, parent: Option<ChannelId>, kind: ChannelKind) {
        if let Some(client) = self.client_mut() {
            client.context = None;
            client
                .manage
                .open(Dialog::NewChannel(Box::new(NewChannelDialog {
                    guild,
                    parent,
                    kind,
                    name: focused(TextEdit::new("")),
                    private: false,
                })));
        }
    }

    pub fn change_new_channel(&mut self, change: impl FnOnce(&mut NewChannelDialog)) {
        if let Some(Dialog::NewChannel(dialog)) = self
            .client_mut()
            .and_then(|client| client.manage.dialog.as_mut())
        {
            change(dialog);
        }
    }

    pub fn submit_new_channel(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        if client.manage.busy.is_some() {
            return;
        }
        let Some(Dialog::NewChannel(dialog)) = &client.manage.dialog else {
            return;
        };
        let Some(name) = written(&dialog.name) else {
            client.manage.error = Some("Give it a name first.".to_owned());
            return;
        };
        let cache = client.session.cache();
        let overwrites = if dialog.private {
            hidden_from_others(dialog.guild, cache.me().map(|me| me.id), dialog.kind)
        } else {
            dialog
                .parent
                .and_then(|parent| cache.channel(parent))
                .map(|parent| parent.permission_overwrites.clone())
                .unwrap_or_default()
        };
        drop(cache);
        let request = ServerRequest::CreateChannel {
            guild: dialog.guild,
            channel: NewChannel {
                name,
                kind: dialog.kind,
                parent: dialog.parent,
                overwrites,
            },
        };
        client.run(request, None);
    }

    pub fn open_channel_settings(&mut self, channel: ChannelId, tab: ChannelTab) {
        let Some(client) = self.client_mut() else {
            return;
        };
        client.context = None;
        client.manage.error = None;
        let same = client
            .manage
            .editor
            .as_ref()
            .is_some_and(|editor| editor.channel == channel);
        if !same || client.manage.page.is_none() {
            let cache = client.session.cache();
            let editor = cache.channel(channel).map(ChannelEditor::new);
            drop(cache);
            client.manage.editor = editor;
        }
        client.manage.page = Some(Page::Channel(channel, tab));
    }

    pub fn edit_channel(&mut self, change: impl FnOnce(&mut ChannelEditor)) {
        if let Some(editor) = self
            .client_mut()
            .and_then(|client| client.manage.editor.as_mut())
        {
            change(editor);
        }
    }

    pub fn save_channel(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        if client.manage.busy.is_some() {
            return;
        }
        let Some(editor) = &client.manage.editor else {
            return;
        };
        let cache = client.session.cache();
        let changes = cache
            .channel(editor.channel)
            .map(|channel| editor.changes(channel))
            .unwrap_or_default();
        drop(cache);
        if changes.is_empty() {
            return;
        }
        let request = ServerRequest::EditChannel {
            channel: editor.channel,
            changes,
        };
        client.run(request, None);
    }

    pub fn delete_channel(&mut self, channel: ChannelId) {
        if let Some(client) = self.client_mut() {
            client.context = None;
            client.confirm = Some(Confirm::DeleteChannel(channel));
        }
    }

    pub fn move_channel(&mut self, dragged: ChannelId, onto: ChannelId) {
        let Some(client) = self.client_mut() else {
            return;
        };
        client.manage.drop_on = None;
        let cache = client.session.cache();
        let places = cache.arrange(ChannelMove { dragged, onto });
        let guild = cache.channel(dragged).and_then(|channel| channel.guild_id);
        drop(cache);
        if let Some(guild) = guild.filter(|_| !places.is_empty()) {
            client
                .session
                .manage(ServerRequest::ArrangeChannels { guild, places }, None);
        }
    }

    pub fn drag_over(&mut self, channel: Option<ChannelId>) {
        if let Some(client) = self.client_mut() {
            client.manage.drop_on = channel;
        }
    }

    pub fn choose_overwrite(&mut self, kind: u8, target: u64) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let cache = client.session.cache();
        let known = client
            .manage
            .editor
            .as_ref()
            .and_then(|editor| cache.channel(editor.channel))
            .and_then(|channel| {
                channel
                    .permission_overwrites
                    .iter()
                    .find(|overwrite| overwrite.id.get() == target)
                    .copied()
            });
        drop(cache);
        self.edit_channel(|editor| {
            editor.adding = false;
            editor.search.clear();
            editor.overwrite = Some(known.unwrap_or(Overwrite {
                id: discidium_core::model::Id::new(target),
                kind,
                allow: Permissions::NONE,
                deny: Permissions::NONE,
            }));
        });
    }

    pub fn set_stance(&mut self, bit: Permissions, wanted: Stance) {
        self.edit_channel(|editor| {
            if let Some(overwrite) = &mut editor.overwrite {
                overwrite.allow.0 &= !bit.0;
                overwrite.deny.0 &= !bit.0;
                match wanted {
                    Stance::Allow => overwrite.allow.0 |= bit.0,
                    Stance::Deny => overwrite.deny.0 |= bit.0,
                    Stance::Inherit => {}
                }
            }
        });
    }

    pub fn save_overwrite(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some((channel, Some(overwrite))) = client
            .manage
            .editor
            .as_ref()
            .map(|editor| (editor.channel, editor.overwrite))
        else {
            return;
        };
        if client.manage.busy.is_none() {
            client.run(ServerRequest::SetOverwrite { channel, overwrite }, None);
        }
    }

    pub fn remove_overwrite(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(editor) = &mut client.manage.editor else {
            return;
        };
        let channel = editor.channel;
        if let Some(overwrite) = editor.overwrite.take() {
            client.run(
                ServerRequest::RemoveOverwrite {
                    channel,
                    target: overwrite.id.get(),
                },
                None,
            );
        }
    }
}

impl ClientScreen {
    pub(super) fn next_unlock(&self) -> Option<u64> {
        let cache = self.session.cache();
        let channel = cache.channel(self.channel?)?;
        let silenced = channel
            .guild_id
            .zip(cache.me())
            .and_then(|(guild, me)| cache.timed_out_until(guild, me.id));
        [silenced, cache.can_send_at(channel)]
            .into_iter()
            .flatten()
            .min()
    }

    pub(super) fn must_wait(&self, channel: ChannelId) -> bool {
        let cache = self.session.cache();
        cache
            .channel(channel)
            .is_some_and(|channel| cache.can_send_at(channel).is_some())
    }

    pub(super) fn channel_gone(&mut self, channel: ChannelId) {
        if matches!(self.manage.page, Some(Page::Channel(open, _)) if open == channel) {
            self.manage.page = None;
            self.manage.editor = None;
        }
        let open = self.channel == Some(channel);
        if open {
            self.leave_channel();
        }
        self.drafts.remove(&channel);
        self.polls.remove(&channel);
        self.manage.unposted.remove(&channel);
        if open {
            self.refresh();
        }
    }
}
