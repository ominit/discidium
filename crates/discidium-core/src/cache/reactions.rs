use discidium_model::{ReactionCounts, ReactionEmoji};

use super::*;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Reactors {
    emoji: ReactionEmoji,
    users: Vec<UserId>,
    progress: Progress,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Progress {
    Partial,
    Asked,
    Loaded,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReactorQuery {
    pub emoji: ReactionEmoji,
    pub normal: bool,
    pub burst: bool,
}

impl MessageEntry {
    fn reactors_mut(&mut self, emoji: &ReactionEmoji) -> Option<&mut Reactors> {
        self.reactors
            .iter_mut()
            .find(|reactors| reactors.emoji.same(emoji))
    }

    fn note_reactor(&mut self, emoji: &ReactionEmoji, user: UserId, added: bool, first: bool) {
        let known = match self.reactors_mut(emoji) {
            Some(known) => known,
            None if added => {
                self.reactors.push(Reactors {
                    emoji: emoji.clone(),
                    users: Vec::new(),
                    progress: Progress::Partial,
                });
                let Some(known) = self.reactors.last_mut() else {
                    return;
                };
                known
            }
            None => return,
        };
        known.users.retain(|id| *id != user);
        if added {
            known.users.push(user);
        }
        if first {
            known.progress = Progress::Loaded;
        }
    }

    pub(super) fn forget_reactors(&mut self, emoji: Option<&ReactionEmoji>) {
        self.reactors
            .retain(|known| emoji.is_some_and(|emoji| !known.emoji.same(emoji)));
    }
}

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
        let found = reactions
            .iter()
            .position(|reaction| reaction.emoji.same(&emoji));
        let mut gone = false;
        match found {
            Some(index) => {
                if let Some(reaction) = reactions.get_mut(index) {
                    reaction.count = if added {
                        reaction.count.saturating_add(1)
                    } else {
                        reaction.count.saturating_sub(1)
                    };
                    let kind = if change.is_super() {
                        &mut reaction.count_details.burst
                    } else {
                        &mut reaction.count_details.normal
                    };
                    *kind = if added {
                        kind.saturating_add(1)
                    } else {
                        kind.saturating_sub(1)
                    };
                    if mine && change.is_super() {
                        reaction.me_burst = added;
                    } else if mine {
                        reaction.me = added;
                    }
                    if reaction.count == 0 {
                        reactions.remove(index);
                        gone = true;
                    }
                }
            }
            None if added => reactions.push(Reaction {
                count: 1,
                count_details: ReactionCounts {
                    burst: u32::from(change.is_super()),
                    normal: u32::from(!change.is_super()),
                },
                me: mine && !change.is_super(),
                me_burst: mine && change.is_super(),
                emoji: emoji.clone(),
            }),
            None => {}
        }
        if gone {
            entry.forget_reactors(Some(&emoji));
        } else if let Some(user) = change.user_id {
            entry.note_reactor(&emoji, user, added, added && found.is_none());
        }
    }

    pub fn reactors(
        &self,
        channel: ChannelId,
        message: MessageId,
        emoji: &ReactionEmoji,
    ) -> Option<Vec<&User>> {
        let known = self
            .messages
            .get(&channel)?
            .get(message)?
            .reactors
            .iter()
            .find(|known| known.emoji.same(emoji) && known.progress == Progress::Loaded)?;
        Some(
            known
                .users
                .iter()
                .filter_map(|id| self.users.get(id))
                .collect(),
        )
    }

    pub(crate) fn ask_reactors(
        &mut self,
        channel: ChannelId,
        message: MessageId,
    ) -> Vec<ReactorQuery> {
        let Some(entry) = self.message_mut(channel, message) else {
            return Vec::new();
        };
        if entry.state != MessageState::Sent {
            return Vec::new();
        }
        let mut wanted = Vec::new();
        for reaction in entry.message.reactions.clone() {
            match entry.reactors_mut(&reaction.emoji) {
                Some(known) if known.progress != Progress::Partial => continue,
                Some(known) => known.progress = Progress::Asked,
                None => entry.reactors.push(Reactors {
                    emoji: reaction.emoji.clone(),
                    users: Vec::new(),
                    progress: Progress::Asked,
                }),
            }
            wanted.push(ReactorQuery {
                normal: reaction.count > reaction.count_details.burst,
                burst: reaction.count_details.burst > 0,
                emoji: reaction.emoji,
            });
        }
        wanted
    }

    pub(crate) fn unask_reactors(
        &mut self,
        channel: ChannelId,
        message: MessageId,
        emoji: &ReactionEmoji,
    ) {
        if let Some(known) = self
            .message_mut(channel, message)
            .and_then(|entry| entry.reactors_mut(emoji))
        {
            known.progress = Progress::Partial;
        }
    }

    pub(crate) fn set_reactors(
        &mut self,
        channel: ChannelId,
        message: MessageId,
        emoji: &ReactionEmoji,
        found: Vec<User>,
    ) {
        self.version = self.version.wrapping_add(1);
        let Some(known) = self
            .message_mut(channel, message)
            .and_then(|entry| entry.reactors_mut(emoji))
        else {
            return;
        };
        let mut users: Vec<UserId> = found.iter().map(|user| user.id).collect();
        for user in &known.users {
            if !users.contains(user) {
                users.push(*user);
            }
        }
        known.users = users;
        known.progress = Progress::Loaded;
        for user in found {
            self.users.entry(user.id).or_insert(user);
        }
    }
}
