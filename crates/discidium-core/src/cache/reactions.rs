use super::*;

impl Cache {
    pub(super) fn message_mut(
        &mut self,
        channel: ChannelId,
        message: MessageId,
    ) -> Option<&mut MessageEntry> {
        let messages = self.messages.get_mut(&channel)?;
        let index = messages.position(message).ok()?;
        messages.entries.get_mut(index)
    }

    pub(super) fn react(&mut self, change: &ReactionChange, added: bool) {
        let mine = self
            .me
            .as_ref()
            .is_some_and(|me| Some(me.id) == change.user_id);
        let Some(emoji) = change.emoji.clone() else {
            return;
        };
        let Some(entry) = self.message_mut(change.channel_id, change.message_id) else {
            return;
        };
        let reactions = &mut entry.message.reactions;
        match reactions
            .iter()
            .position(|reaction| reaction.emoji.same(&emoji))
        {
            Some(index) => {
                if let Some(reaction) = reactions.get_mut(index) {
                    reaction.count = if added {
                        reaction.count.saturating_add(1)
                    } else {
                        reaction.count.saturating_sub(1)
                    };
                    if mine {
                        reaction.me = added;
                    }
                    if reaction.count == 0 {
                        reactions.remove(index);
                    }
                }
            }
            None if added => reactions.push(Reaction {
                count: 1,
                me: mine,
                emoji,
            }),
            None => {}
        }
    }
}
