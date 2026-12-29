use discidium_model::RelationshipKind;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::*;

const FORMAT: u32 = 1;

#[derive(Serialize, Deserialize)]
pub struct OfflineSnapshot {
    format: u32,
    me: User,
    guild_order: Vec<GuildId>,
    guilds: BTreeMap<GuildId, GuildInfo>,
    channels: BTreeMap<ChannelId, Channel>,
    users: BTreeMap<UserId, User>,
    messages: BTreeMap<ChannelId, Messages>,
    waiting_chats: BTreeMap<GuildId, BTreeMap<ChannelId, Messages>>,
    #[serde(default)]
    waiting_dms: BTreeMap<ChannelId, recent::Direct>,
    previews: VecDeque<(ChannelId, Vec<MessageId>)>,
    read: BTreeMap<ChannelId, ReadMark>,
    member_lists: BTreeMap<GuildId, members::MemberList>,
    #[serde(default)]
    waiting_metadata: BTreeMap<GuildId, reconnect::GuildMetadata>,
    muted_guilds: BTreeSet<GuildId>,
    muted_channels: BTreeSet<ChannelId>,
    collapsed: BTreeSet<ChannelId>,
    required_action: Option<String>,
    latest_replies: BTreeMap<ChannelId, Message>,
    joined_threads: BTreeSet<ChannelId>,
    guild_alerts: BTreeMap<GuildId, (u8, bool)>,
    channel_alerts: BTreeMap<ChannelId, u8>,
    forums: super::forums::SavedForums,
    pins: BTreeMap<ChannelId, Vec<Message>>,
    relationships: BTreeMap<UserId, RelationshipKind>,
    profiles: super::profiles::SavedProfiles,
    guild_members: Vec<((GuildId, UserId), GuildMember)>,
    timed_out: Vec<((GuildId, UserId), u64)>,
    settings: UserSettings,
    favorite_gifs: Option<FavoriteGifs>,
    sticker_packs: stickers::Packs,
    notes: BTreeMap<UserId, String>,
}

impl OfflineSnapshot {
    pub fn encode(&self) -> serde_json::Result<Vec<u8>> {
        serde_json::to_vec(self)
    }
}

fn cacheable(row: &MessageEntry) -> bool {
    row.state == MessageState::Sent && !row.message.is_ephemeral()
}

impl Serialize for MessageRows {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(
            self.iter()
                .filter(|row| cacheable(row))
                .map(|row| &row.message),
        )
    }
}

impl<'de> Deserialize<'de> for MessageRows {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let messages = Vec::<Message>::deserialize(deserializer)?;
        let entries = messages
            .into_iter()
            .map(|message| MessageEntry::new(message, MessageState::Sent))
            .collect();
        Ok(Self(Arc::new(entries)))
    }
}

impl Cache {
    pub fn offline_snapshot(&self) -> Option<OfflineSnapshot> {
        Some(OfflineSnapshot {
            format: FORMAT,
            me: self.me.clone()?,
            guild_order: self.guild_order.clone(),
            guilds: self.guilds.clone(),
            channels: self.channels.clone(),
            users: self.users.clone(),
            messages: self.messages.clone(),
            waiting_chats: self.waiting_chats.clone(),
            waiting_dms: self.waiting_dms.clone(),
            previews: self.previews.clone(),
            read: self.read.clone(),
            member_lists: self.member_lists.clone(),
            waiting_metadata: self.waiting_metadata.clone(),
            muted_guilds: self.muted_guilds.clone(),
            muted_channels: self.muted_channels.clone(),
            collapsed: self.collapsed.clone(),
            required_action: self.required_action.clone(),
            latest_replies: self
                .latest_replies
                .iter()
                .filter(|(_, reply)| !reply.is_ephemeral())
                .map(|(&id, reply)| (id, reply.clone()))
                .collect(),
            joined_threads: self.joined_threads.clone(),
            guild_alerts: self.guild_alerts.clone(),
            channel_alerts: self.channel_alerts.clone(),
            forums: self.forums.saved(),
            pins: self.pins.clone(),
            relationships: self.relationships.clone(),
            profiles: self.profiles.saved(),
            guild_members: self
                .guild_members
                .iter()
                .map(|(&key, member)| (key, member.clone()))
                .collect(),
            timed_out: self
                .servers
                .timed_out
                .iter()
                .map(|(&key, &until)| (key, until))
                .collect(),
            settings: self.settings.clone(),
            favorite_gifs: self.favorite_gifs.clone(),
            sticker_packs: self.sticker_packs.clone(),
            notes: self.notes.clone(),
        })
    }

    pub fn from_offline(bytes: &[u8], account: UserId) -> Option<Self> {
        Self::from_snapshot(serde_json::from_slice(bytes).ok()?, account)
    }

    pub fn from_snapshot(mut saved: OfflineSnapshot, account: UserId) -> Option<Self> {
        if saved.format != FORMAT || saved.me.id != account {
            return None;
        }
        for (&channel, history) in saved
            .messages
            .iter_mut()
            .chain(saved.waiting_chats.values_mut().flatten())
            .chain(
                saved
                    .waiting_dms
                    .iter_mut()
                    .map(|(id, dm)| (id, &mut dm.history)),
            )
        {
            if !history.entries.iter().all(cacheable) {
                history.entries.retain(cacheable);
            }
            if history.entries.len() > MESSAGES_PER_CHANNEL
                || history
                    .entries
                    .iter()
                    .any(|row| row.message.channel_id != channel)
                || !history
                    .entries
                    .iter()
                    .map(|row| row.message.id)
                    .is_sorted_by(|a, b| a < b)
            {
                return None;
            }
            if !history.entries.is_empty() || history.history_loaded || history.needs_refresh() {
                history.invalidate();
            }
        }
        saved.messages.retain(|_, history| history.needs_refresh());
        let mut cache = Self {
            version: 1,
            me: Some(saved.me),
            guild_order: saved.guild_order,
            guilds: saved.guilds,
            channels: saved.channels,
            users: saved.users,
            messages: saved.messages,
            waiting_chats: saved.waiting_chats,
            waiting_dms: saved.waiting_dms,
            read: saved.read,
            member_lists: saved.member_lists,
            waiting_metadata: saved.waiting_metadata,
            muted_guilds: saved.muted_guilds,
            muted_channels: saved.muted_channels,
            collapsed: saved.collapsed,
            required_action: saved.required_action,
            latest_replies: saved.latest_replies,
            joined_threads: saved.joined_threads,
            guild_alerts: saved.guild_alerts,
            channel_alerts: saved.channel_alerts,
            forums: saved.forums.restore(),
            pins: saved.pins,
            relationships: saved.relationships,
            profiles: saved.profiles.restore(),
            guild_members: saved.guild_members.into_iter().collect(),
            settings: saved.settings,
            favorite_gifs: saved.favorite_gifs,
            sticker_packs: saved.sticker_packs,
            notes: saved.notes,
            ..Self::default()
        };
        cache.servers.timed_out = saved.timed_out.into_iter().collect();
        for (channel, ids) in saved.previews {
            if cache.messages.contains_key(&channel) {
                cache.restore_preview(channel, ids);
            }
        }
        Some(cache)
    }
}

#[cfg(test)]
mod tests;
