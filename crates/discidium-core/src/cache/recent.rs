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
            .filter(|first| !reached_start && self.get(*first).is_some());
        self.reached_start &= overlap.is_some();
        self.entries.retain(|row| {
            row.state != MessageState::Sent
                || row.message.id > last
                || overlap.is_some_and(|first| row.message.id < first)
        });
    }
}

impl Cache {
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
            if self.can_preview(id) {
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
