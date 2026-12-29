use std::sync::Arc;

use super::*;

const RECENT: usize = 8;
const TAIL: usize = 50;

impl Messages {
    pub fn needs_refresh(&self) -> bool {
        self.refresh_through.is_some()
    }

    pub(super) fn invalidate(&mut self) {
        self.refresh_through = Some(
            self.entries
                .iter()
                .rev()
                .find(|row| row.state == MessageState::Sent)
                .map_or(MessageId::new(0), |row| row.message.id),
        );
        self.history_loaded = false;
    }

    pub(super) fn replace_stale(&mut self, page: &[Message], reached_start: bool) {
        let Some(last) = self.refresh_through.take() else {
            return;
        };
        let overlap = page
            .iter()
            .map(|message| message.id)
            .min()
            .filter(|first| !reached_start && *first <= last && self.get(*first).is_some());
        self.reached_start &= overlap.is_some();
        self.entries.retain(|row| {
            row.state != MessageState::Sent
                || row.message.id > last
                || overlap.is_some_and(|first| row.message.id < first)
        });
    }
}

pub(super) struct Load {
    token: Arc<()>,
    deleted: BTreeSet<MessageId>,
}

impl Cache {
    pub(super) fn deleted(&mut self, channel: ChannelId, message: MessageId) {
        if let Some(load) = self.loading_history.get_mut(&channel) {
            load.deleted.insert(message);
        }
        if let Some(history) = self.messages.get_mut(&channel) {
            history.remove(message);
        }
        self.forget_reply(channel, message);
    }

    pub fn preview_waiting(&self, channel: ChannelId) -> bool {
        !self.loading_history.is_empty() && !self.history_loading(channel)
    }

    pub(crate) fn history_loading(&self, channel: ChannelId) -> bool {
        self.loading_history.contains_key(&channel)
    }

    pub(crate) fn start_history(&mut self, channel: ChannelId, preview: bool) -> Option<Arc<()>> {
        if self.history_loading(channel) || (preview && !self.loading_history.is_empty()) {
            return None;
        }
        let token = Arc::new(());
        self.loading_history.insert(
            channel,
            Load {
                token: Arc::clone(&token),
                deleted: BTreeSet::new(),
            },
        );
        if preview {
            self.begin_preview(channel);
        }
        Some(token)
    }

    pub(crate) fn finish_history(
        &mut self,
        channel: ChannelId,
        token: &Arc<()>,
    ) -> Option<BTreeSet<MessageId>> {
        if !Arc::ptr_eq(&self.loading_history.get(&channel)?.token, token) {
            return None;
        }
        self.loading_history
            .remove(&channel)
            .map(|load| load.deleted)
    }

    pub fn history_stale(&self, channel: ChannelId) -> bool {
        self.messages
            .get(&channel)
            .is_some_and(Messages::needs_refresh)
    }

    pub(crate) fn can_ack_visible(&self, channel: ChannelId) -> bool {
        if self
            .channel(channel)
            .is_some_and(|info| info.kind.has_posts())
        {
            return true;
        }
        self.messages
            .get(&channel)
            .is_some_and(|history| history.history_loaded && !history.detached)
    }

    pub(crate) fn check_latest(&mut self, id: ChannelId, last: MessageId) {
        if let Some(history) = self.messages.get_mut(&id)
            && history.history_loaded
            && !history.detached
            && history
                .entries
                .iter()
                .rev()
                .find(|row| row.state == MessageState::Sent)
                .is_none_or(|row| row.message.id < last)
        {
            history.invalidate();
            self.loading_history.remove(&id);
        }
    }

    pub(crate) fn visit_chat(&mut self, channel: ChannelId) {
        self.take_preview(channel);
        self.recent_chats.retain(|chat| *chat != channel);
        if self.recent_chats.len() == RECENT {
            self.recent_chats.pop_front();
        }
        self.recent_chats.push_back(channel);
    }

    pub(super) fn take_recent_chats(&mut self) -> Vec<(ChannelId, Messages)> {
        self.recent_chats
            .drain(..)
            .filter_map(|id| {
                let mut history = self.messages.remove(&id)?;
                if history.detached {
                    return None;
                }
                history
                    .entries
                    .retain(|row| row.state == MessageState::Sent);
                let drop = history.entries.len().saturating_sub(TAIL);
                history.reached_start &= drop == 0;
                history.entries.drain(..drop);
                history.entries.shrink_to_fit();
                history.invalidate();
                (!history.entries.is_empty()).then_some((id, history))
            })
            .collect()
    }

    pub(super) fn restore_chats(&mut self, chats: Vec<(ChannelId, Messages)>) {
        for (id, history) in chats {
            if self.can_restore_chat(id) {
                self.recent_chats.push_back(id);
                self.messages.insert(id, history);
            }
        }
    }

    pub(crate) fn forget_stale(&mut self, channel: ChannelId) {
        if let Some(history) = self.messages.get_mut(&channel)
            && history.needs_refresh()
        {
            history.replace_stale(&[], false);
            self.version = self.version.wrapping_add(1);
        }
    }
}

#[cfg(test)]
mod tests;
