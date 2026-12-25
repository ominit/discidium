use discidium_model::GuildSettings;

use super::*;

impl Cache {
    pub(super) fn note_read_state(&mut self, message: &Message) {
        let Some(me) = self.me.as_ref().map(|me| me.id) else {
            return;
        };
        if message.author.id == me {
            let mark = self.read.entry(message.channel_id).or_default();
            mark.last_read = Some(message.id);
            mark.mentions = 0;
            return;
        }
        let Some(channel) = self.channels.get(&message.channel_id) else {
            return;
        };
        let mentioned = !self.is_blocked(message.author.id)
            && (channel.kind.is_private() || self.mentions_me(message));

        let previous = channel.last_message_id;
        let mark = self.read.entry(message.channel_id).or_insert(ReadMark {
            last_read: previous,
            ..ReadMark::default()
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

    pub fn newest_mention(&self) -> Option<&Channel> {
        let mentioned = self.read.iter().filter(|(_, mark)| mark.mentions > 0);
        mentioned
            .filter_map(|(channel, _)| self.channels.get(channel))
            .filter(|channel| {
                if channel.kind.is_private() {
                    !self.is_muted(channel)
                } else {
                    channel.kind.has_text() && self.can_view(channel)
                }
            })
            .max_by_key(|channel| channel.last_message_id)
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
        let mut unread = false;
        let mut mentions: u32 = 0;
        for id in &info.channels {
            let mentioned = self.mentions(*id);
            if unread && mentioned == 0 {
                continue;
            }
            let Some(channel) = self.channels.get(id) else {
                continue;
            };
            let news = !unread && self.is_unread(channel) && !self.is_muted(channel);
            if (news || mentioned > 0) && channel.kind.has_text() && self.can_view(channel) {
                unread |= news;
                mentions = mentions.saturating_add(mentioned);
            }
        }
        (unread, mentions)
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

    pub fn changed_read_flags(&mut self, channel: ChannelId) -> Option<u8> {
        let info = self.channels.get(&channel)?;
        let flags = if info.kind.is_thread() {
            2
        } else {
            u8::from(info.guild_id.is_some())
        };
        let mark = self.read.entry(channel).or_default();
        (mark.flags.replace(flags) != Some(flags)).then_some(flags)
    }
}

pub const ALERT_ALL: u8 = 0;
pub const ALERT_MENTIONS: u8 = 1;
pub const ALERT_NOTHING: u8 = 2;
const ALERT_INHERIT: u8 = 3;

impl Cache {
    pub fn guild_alerts(&self, guild: GuildId) -> u8 {
        self.guild_alerts
            .get(&guild)
            .map_or(ALERT_MENTIONS, |(level, _)| *level)
    }

    pub fn set_guild_alerts(&mut self, guild: GuildId, level: u8) {
        self.version = self.version.wrapping_add(1);
        let entry = self
            .guild_alerts
            .entry(guild)
            .or_insert((ALERT_MENTIONS, false));
        entry.0 = level;
    }

    pub fn should_alert(&self, message: &Message) -> bool {
        let Some(me) = self.me.as_ref() else {
            return false;
        };
        if message.author.id == me.id || self.is_blocked(message.author.id) {
            return false;
        }
        let Some(channel) = self.channels.get(&message.channel_id) else {
            return false;
        };
        if self.is_muted(channel) {
            return false;
        }
        let Some(guild) = channel.guild_id else {
            return true;
        };
        let (guild_level, suppress_everyone) = self
            .guild_alerts
            .get(&guild)
            .copied()
            .unwrap_or((ALERT_MENTIONS, false));
        let level = self
            .channel_alerts
            .get(&channel.id)
            .or_else(|| {
                channel
                    .parent_id
                    .and_then(|parent| self.channel_alerts.get(&parent))
            })
            .copied()
            .unwrap_or(guild_level);
        match level {
            ALERT_ALL => true,
            ALERT_MENTIONS => {
                let direct = message.mentions.iter().any(|user| user.id == me.id);
                direct || (!suppress_everyone && self.mentions_me(message))
            }
            _ => false,
        }
    }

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
            self.guild_alerts.insert(
                guild,
                (
                    settings.message_notifications.unwrap_or(ALERT_MENTIONS),
                    settings.suppress_everyone,
                ),
            );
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
            match channel.message_notifications {
                Some(level) if level != ALERT_INHERIT => {
                    self.channel_alerts.insert(channel.channel_id, level);
                }
                Some(_) | None => {
                    self.channel_alerts.remove(&channel.channel_id);
                }
            }
            if channel.collapsed {
                self.collapsed.insert(channel.channel_id);
            } else {
                self.collapsed.remove(&channel.channel_id);
            }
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
