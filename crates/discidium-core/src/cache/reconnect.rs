use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Fetch {
    Loading(Instant),
    Current,
}

pub(super) struct Metadata {
    notes: BTreeMap<UserId, String>,
    favorite_gifs: Option<FavoriteGifs>,
    guilds: BTreeMap<GuildId, GuildMetadata>,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct GuildMetadata {
    members: Option<members::MemberList>,
    replies: BTreeMap<ChannelId, Message>,
}

impl Cache {
    pub(super) fn take_metadata(&mut self) -> Metadata {
        let mut guilds = std::mem::take(&mut self.waiting_metadata);
        for (guild, list) in std::mem::take(&mut self.member_lists) {
            if !self.guild(guild).is_some_and(|info| info.unavailable) {
                guilds.entry(guild).or_default().members = Some(list);
            }
        }
        for (id, reply) in std::mem::take(&mut self.latest_replies) {
            if !reply.is_ephemeral()
                && let Some(guild) = self.channel(id).and_then(|thread| thread.guild_id)
            {
                guilds.entry(guild).or_default().replies.insert(id, reply);
            }
        }
        Metadata {
            notes: std::mem::take(&mut self.notes),
            favorite_gifs: self.favorite_gifs.take(),
            guilds,
        }
    }

    pub(super) fn restore_metadata(&mut self, metadata: Metadata) {
        if self.me().is_some_and(|me| !me.bot) {
            self.notes = metadata.notes;
            self.favorite_gifs = metadata.favorite_gifs;
        }
        for (guild, saved) in metadata.guilds {
            if self.guilds.contains_key(&guild) {
                self.waiting_metadata.insert(guild, saved);
                self.restore_guild_metadata(guild);
            }
        }
    }

    pub(super) fn restore_guild_metadata(&mut self, guild: GuildId) {
        if self.guild(guild).is_none_or(|info| info.unavailable) {
            return;
        }
        let Some(saved) = self.waiting_metadata.remove(&guild) else {
            return;
        };
        if self.required_action().is_some() {
            return;
        }
        if let Some(list) = saved.members {
            self.restore_member_list(guild, list);
        }
        for (id, reply) in saved.replies {
            if self.channel(id).is_some_and(|thread| {
                thread.guild_id == Some(guild)
                    && thread.kind.is_thread()
                    && thread.message_count != Some(0)
                    && thread.last_message_id.is_none_or(|last| last >= reply.id)
            }) && self.can_restore_chat(id)
            {
                self.latest_replies.entry(id).or_insert(reply);
            }
        }
    }

    pub(super) fn forget_channel_metadata(&mut self, channel: ChannelId) {
        self.member_channels.retain(|_, id| *id != channel);
        self.member_lists.retain(|_, list| !list.scoped_to(channel));
        for saved in self.waiting_metadata.values_mut() {
            saved.replies.remove(&channel);
            saved.members.take_if(|list| list.scoped_to(channel));
        }
    }

    pub(super) fn forget_waiting_reply(&mut self, thread: ChannelId, message: MessageId) {
        for saved in self.waiting_metadata.values_mut() {
            if saved
                .replies
                .get(&thread)
                .is_some_and(|reply| reply.id == message)
            {
                saved.replies.remove(&thread);
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests;
