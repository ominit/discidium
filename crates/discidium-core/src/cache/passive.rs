use discidium_model::gateway::PassiveUpdate;

use super::*;

impl Cache {
    pub(super) fn apply_passive_update(&mut self, update: &PassiveUpdate) {
        for member in &update.updated_members {
            self.remember_guild_member(update.guild_id, member);
        }
        for unread in &update.updated_channels {
            if let Some(last) = unread.last_message_id {
                self.note_last_message(unread.id, last);
            }
        }
        for state in &update.updated_voice_states {
            self.set_voice_state(update.guild_id, state);
        }
        for user in &update.removed_voice_states {
            self.voice.remove(&(update.guild_id, *user));
        }
    }

    fn note_last_message(&mut self, id: ChannelId, last: MessageId) {
        let Some(channel) = self.channels.get_mut(&id) else {
            return;
        };
        let previous = channel.last_message_id;
        if previous.is_some_and(|previous| previous >= last) {
            return;
        }
        channel.last_message_id = Some(last);
        if let Some(history) = self.messages.get_mut(&id)
            && history.history_loaded
            && !history.detached
            && history.get(last).is_none()
        {
            history.invalidate();
            self.loading_history.remove(&id);
        }
        self.read.entry(id).or_insert(ReadMark {
            last_read: previous,
            ..ReadMark::default()
        });
    }
}
