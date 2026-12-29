use super::*;

const KEEP: usize = 6;

impl Cache {
    pub fn can_preview(&self, id: ChannelId) -> bool {
        self.channel(id)
            .is_some_and(|channel| !matches!(channel.kind, ChannelKind::Voice | ChannelKind::Stage))
            && self.can_restore_chat(id)
    }

    pub(super) fn can_restore_chat(&self, id: ChannelId) -> bool {
        let Some(channel) = self.channel(id) else {
            return false;
        };
        if self.required_action().is_some() || self.me.is_none() {
            return false;
        }
        if channel.kind.is_private() {
            return true;
        }
        if !(channel.kind.has_text() || channel.kind.has_posts())
            || channel
                .guild_id
                .and_then(|guild| self.guild(guild))
                .is_none_or(|guild| guild.unavailable)
            || (channel.kind.is_thread() && self.thread_parent(channel).id == id)
        {
            return false;
        }
        let allowed = self.allowed_in(channel);
        allowed.contains(Permissions::VIEW_CHANNEL)
            && allowed.contains(Permissions::READ_MESSAGE_HISTORY)
            && (!matches!(channel.kind, ChannelKind::Voice | ChannelKind::Stage)
                || allowed.contains(Permissions::CONNECT))
            && (channel.kind != ChannelKind::PrivateThread
                || self.is_joined(id)
                || allowed.contains(Permissions::MANAGE_THREADS))
    }

    pub(crate) fn begin_preview(&mut self, channel: ChannelId) {
        self.restore_preview(channel, Vec::new());
    }

    pub(super) fn restore_preview(&mut self, channel: ChannelId, ids: Vec<MessageId>) {
        if self.previews.iter().any(|(id, _)| *id == channel) {
            return;
        }
        while self.previews.len() >= KEEP
            && let Some((old, ids)) = self.previews.pop_front()
        {
            self.discard_preview(old, &ids);
        }
        self.previews.push_back((channel, ids));
    }

    fn discard_preview(&mut self, channel: ChannelId, ids: &[MessageId]) {
        if let Some(messages) = self.messages.get_mut(&channel) {
            messages
                .entries
                .retain(|entry| !ids.contains(&entry.message.id));
            if messages.entries.is_empty() {
                self.messages.remove(&channel);
            } else {
                messages.discard_page();
            }
        }
    }

    pub(crate) fn take_preview(&mut self, channel: ChannelId) -> bool {
        let Some(index) = self.previews.iter().position(|(id, _)| *id == channel) else {
            return false;
        };
        if let Some((_, ids)) = self.previews.remove(index)
            && !self.can_preview(channel)
        {
            self.discard_preview(channel, &ids);
        }
        true
    }

    pub(crate) fn remember_preview(&mut self, channel: ChannelId, page: &[Message]) {
        if let Some((_, ids)) = self.previews.iter_mut().find(|(id, _)| *id == channel) {
            let existing = self.messages.get(&channel);
            ids.extend(
                page.iter()
                    .map(|m| m.id)
                    .filter(|&id| existing.is_none_or(|messages| messages.get(id).is_none())),
            );
        }
    }
}

#[cfg(test)]
mod tests;
