use discidium_model::GuildSettings;

use super::*;

impl Cache {
    pub(super) fn note_read_state(&mut self, message: &Message) {
        let Some(me) = self.me.as_ref().map(|me| me.id) else {
            return;
        };
        if message.author.id == me {
            self.read.insert(
                message.channel_id,
                ReadMark {
                    last_read: Some(message.id),
                    mentions: 0,
                },
            );
            return;
        }
        let Some(channel) = self.channels.get(&message.channel_id) else {
            return;
        };
        let mentioned = channel.kind.is_private() || self.mentions_me(message);

        let previous = channel.last_message_id;
        let mark = self.read.entry(message.channel_id).or_insert(ReadMark {
            last_read: previous,
            mentions: 0,
        });
        if mentioned && mark.last_read.is_none_or(|read| read < message.id) {
            mark.mentions = mark.mentions.saturating_add(1);
        }
    }

    pub fn is_unread(&self, channel: &Channel) -> bool {
        let Some(last) = channel.last_message_id else {
            return false;
        };
        self.read
            .get(&channel.id)
            .is_some_and(|mark| mark.last_read.is_none_or(|read| read < last))
    }

    pub fn unread_since(&self, channel: ChannelId) -> Option<MessageId> {
        let info = self.channels.get(&channel)?;
        if !self.is_unread(info) {
            return None;
        }
        self.read.get(&channel)?.last_read
    }

    pub fn mentions(&self, channel: ChannelId) -> u32 {
        self.read.get(&channel).map_or(0, |mark| mark.mentions)
    }

    pub fn is_muted(&self, channel: &Channel) -> bool {
        self.muted_channels.contains(&channel.id)
            || channel
                .parent_id
                .is_some_and(|parent| self.muted_channels.contains(&parent))
            || channel
                .guild_id
                .is_some_and(|guild| self.muted_guilds.contains(&guild))
    }

    pub fn guild_activity(&self, guild: GuildId) -> (bool, u32) {
        let Some(info) = self.guilds.get(&guild) else {
            return (false, 0);
        };
        info.channels
            .iter()
            .filter_map(|id| self.channels.get(id))
            .filter(|channel| channel.kind.has_text() && self.can_view(channel))
            .fold((false, 0), |(unread, mentions), channel| {
                (
                    unread || (!self.is_muted(channel) && self.is_unread(channel)),
                    mentions.saturating_add(self.mentions(channel.id)),
                )
            })
    }

    pub fn mark_read(&mut self, channel: ChannelId) -> Option<MessageId> {
        let last = self.channels.get(&channel)?.last_message_id?;
        let mark = self.read.entry(channel).or_default();
        let changed = mark.last_read.is_none_or(|read| read < last) || mark.mentions > 0;
        mark.last_read = Some(last);
        mark.mentions = 0;
        if changed {
            self.version = self.version.wrapping_add(1);
        }
        changed.then_some(last)
    }
}

impl Cache {
    pub fn is_guild_muted(&self, guild: GuildId) -> bool {
        self.muted_guilds.contains(&guild)
    }

    pub fn is_channel_muted(&self, channel: ChannelId) -> bool {
        self.muted_channels.contains(&channel)
    }

    pub fn set_guild_muted(&mut self, guild: GuildId, muted: bool) {
        self.version = self.version.wrapping_add(1);
        if muted {
            self.muted_guilds.insert(guild);
        } else {
            self.muted_guilds.remove(&guild);
        }
    }

    pub fn set_channel_muted(&mut self, channel: ChannelId, muted: bool) {
        self.version = self.version.wrapping_add(1);
        if muted {
            self.muted_channels.insert(channel);
        } else {
            self.muted_channels.remove(&channel);
        }
    }

    pub fn unread_in_guild(&self, guild: GuildId) -> Vec<(ChannelId, MessageId)> {
        let Some(info) = self.guilds.get(&guild) else {
            return Vec::new();
        };
        info.channels
            .iter()
            .filter_map(|id| self.channels.get(id))
            .filter(|channel| {
                channel.kind.has_text()
                    && (!channel.kind.is_thread() || self.joined_threads.contains(&channel.id))
                    && self.can_view(channel)
                    && (self.is_unread(channel) || self.mentions(channel.id) > 0)
            })
            .filter_map(|channel| Some((channel.id, channel.last_message_id?)))
            .collect()
    }

    pub(super) fn apply_guild_settings(&mut self, settings: &GuildSettings) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| {
                u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
            });
        if let Some(guild) = settings.guild_id {
            if settings.muted_at(now) {
                self.muted_guilds.insert(guild);
            } else {
                self.muted_guilds.remove(&guild);
            }
            let channels = &self.channels;
            self.muted_channels.retain(|id| {
                channels
                    .get(id)
                    .is_none_or(|channel| channel.guild_id != Some(guild))
            });
        }
        for channel in &settings.channel_overrides {
            if channel.muted_at(now) {
                self.muted_channels.insert(channel.channel_id);
            } else {
                self.muted_channels.remove(&channel.channel_id);
            }
        }
    }
}

impl Cache {
    pub fn mark_unread(&mut self, channel: ChannelId, before: MessageId) {
        self.version = self.version.wrapping_add(1);
        let mark = self.read.entry(channel).or_default();
        mark.last_read = Some(before);
    }
}
