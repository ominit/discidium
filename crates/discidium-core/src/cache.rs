use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use discidium_model::gateway::{Event, ReactionChange, Ready};
use discidium_model::{
    Channel, ChannelId, ChannelKind, ClientStatus, Guild, GuildId, Member, Message, MessageId,
    Permissions, Presence, PresenceUser, Reaction, Role, RoleId, Status, User, UserId, Viewer,
};
use serde_json::value::RawValue;

const TYPING_TIMEOUT: Duration = Duration::from_secs(10);
const MESSAGES_PER_CHANNEL: usize = 2_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuildInfo {
    pub id: GuildId,
    pub name: Option<String>,
    pub icon: Option<String>,
    pub unavailable: bool,
    pub owner_id: Option<UserId>,
    pub roles: Vec<Role>,
    my_roles: Option<Vec<RoleId>>,
    channels: Vec<ChannelId>,
}

impl GuildInfo {
    pub fn icon_url(&self, size: u16) -> Option<String> {
        let hash = self.icon.as_deref()?;
        Some(format!(
            "https://cdn.discordapp.com/icons/{}/{hash}.png?size={size}",
            self.id
        ))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MessageState {
    Sent,
    Pending,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct MessageEntry {
    pub message: Message,
    pub state: MessageState,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Messages {
    entries: Vec<MessageEntry>,
    pub history_loaded: bool,
    pub reached_start: bool,
}

impl Messages {
    pub fn entries(&self) -> &[MessageEntry] {
        &self.entries
    }

    pub fn oldest_sent(&self) -> Option<MessageId> {
        self.entries
            .iter()
            .find(|entry| entry.state == MessageState::Sent)
            .map(|entry| entry.message.id)
    }

    fn position(&self, id: MessageId) -> Result<usize, usize> {
        self.entries
            .binary_search_by(|entry| entry.message.id.cmp(&id))
    }

    fn upsert(&mut self, message: Message, state: MessageState) {
        match self.position(message.id) {
            Ok(index) => {
                if let Some(entry) = self.entries.get_mut(index) {
                    *entry = MessageEntry { message, state };
                }
            }
            Err(index) => self.entries.insert(index, MessageEntry { message, state }),
        }
        if self.entries.len() > MESSAGES_PER_CHANNEL {
            let excess = self.entries.len() - MESSAGES_PER_CHANNEL;
            self.entries.drain(..excess);
            self.reached_start = false;
        }
    }

    fn remove(&mut self, id: MessageId) {
        if let Ok(index) = self.position(id) {
            self.entries.remove(index);
        }
    }

    fn take_pending(&mut self, nonce: &str) -> bool {
        let found = self.entries.iter().position(|entry| {
            entry.state != MessageState::Sent && entry.message.nonce_str().as_deref() == Some(nonce)
        });
        if let Some(index) = found {
            self.entries.remove(index);
        }
        found.is_some()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ChannelEntry<'a> {
    pub channel: &'a Channel,
    pub depth: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ReadMark {
    last_read: Option<MessageId>,
    mentions: u32,
}

#[derive(Default)]
pub struct Cache {
    me: Option<User>,
    guild_order: Vec<GuildId>,
    guilds: BTreeMap<GuildId, GuildInfo>,
    channels: BTreeMap<ChannelId, Channel>,
    users: BTreeMap<UserId, User>,
    presences: BTreeMap<UserId, Presence>,
    messages: BTreeMap<ChannelId, Messages>,
    typing: BTreeMap<ChannelId, Vec<(UserId, Instant)>>,
    read: BTreeMap<ChannelId, ReadMark>,
    muted_guilds: BTreeSet<GuildId>,
    muted_channels: BTreeSet<ChannelId>,
    version: u64,
}

impl Cache {
    pub const fn version(&self) -> u64 {
        self.version
    }

    pub const fn me(&self) -> Option<&User> {
        self.me.as_ref()
    }

    pub fn guilds(&self) -> impl Iterator<Item = &GuildInfo> {
        self.guild_order.iter().filter_map(|id| self.guilds.get(id))
    }

    pub fn guild(&self, id: GuildId) -> Option<&GuildInfo> {
        self.guilds.get(&id)
    }

    pub fn channel(&self, id: ChannelId) -> Option<&Channel> {
        self.channels.get(&id)
    }

    pub fn user(&self, id: UserId) -> Option<&User> {
        self.users.get(&id)
    }

    pub fn presence(&self, id: UserId) -> Option<&Presence> {
        self.presences.get(&id)
    }

    pub fn messages(&self, channel: ChannelId) -> Option<&Messages> {
        self.messages.get(&channel)
    }

    pub fn permissions(&self, channel: &Channel) -> Permissions {
        let (Some(guild), Some(me)) = (
            channel.guild_id.and_then(|guild| self.guilds.get(&guild)),
            self.me.as_ref(),
        ) else {
            return Permissions::ALL;
        };
        let Some(my_roles) = &guild.my_roles else {
            return Permissions::ALL;
        };
        Viewer {
            guild: guild.id,
            owner: guild.owner_id,
            roles: &guild.roles,
            user: me.id,
            user_roles: my_roles,
        }
        .in_channel(&channel.permission_overwrites)
    }

    pub fn can_view(&self, channel: &Channel) -> bool {
        self.permissions(channel)
            .contains(Permissions::VIEW_CHANNEL)
    }

    pub fn channel_entries(&self, guild: GuildId) -> Vec<ChannelEntry<'_>> {
        let Some(info) = self.guilds.get(&guild) else {
            return Vec::new();
        };
        let all: Vec<&Channel> = info
            .channels
            .iter()
            .filter_map(|id| self.channels.get(id))
            .filter(|channel| {
                !matches!(
                    channel.kind,
                    ChannelKind::PublicThread
                        | ChannelKind::PrivateThread
                        | ChannelKind::AnnouncementThread
                )
            })
            .collect();
        let channels: Vec<&Channel> = all
            .iter()
            .copied()
            .filter(|channel| {
                if channel.kind != ChannelKind::Category {
                    return self.can_view(channel);
                }
                let mut children = all
                    .iter()
                    .filter(|child| child.parent_id == Some(channel.id))
                    .peekable();
                if children.peek().is_none() {
                    return self.can_view(channel);
                }
                children.any(|child| self.can_view(child))
            })
            .collect();
        let sort_key = |channel: &&Channel| {
            let voice_like = matches!(channel.kind, ChannelKind::Voice | ChannelKind::Stage);
            (voice_like, channel.position.unwrap_or_default(), channel.id)
        };
        let mut top: Vec<&Channel> = channels
            .iter()
            .copied()
            .filter(|channel| channel.kind != ChannelKind::Category && channel.parent_id.is_none())
            .collect();
        top.sort_by_key(sort_key);
        let mut categories: Vec<&Channel> = channels
            .iter()
            .copied()
            .filter(|channel| channel.kind == ChannelKind::Category)
            .collect();
        categories.sort_by_key(|channel| (channel.position.unwrap_or_default(), channel.id));

        let mut entries: Vec<ChannelEntry<'_>> = top
            .into_iter()
            .map(|channel| ChannelEntry { channel, depth: 0 })
            .collect();
        for category in categories {
            entries.push(ChannelEntry {
                channel: category,
                depth: 0,
            });
            let mut children: Vec<&Channel> = channels
                .iter()
                .copied()
                .filter(|channel| {
                    channel.kind != ChannelKind::Category && channel.parent_id == Some(category.id)
                })
                .collect();
            children.sort_by_key(sort_key);
            entries.extend(
                children
                    .into_iter()
                    .map(|channel| ChannelEntry { channel, depth: 1 }),
            );
        }
        let placed: Vec<ChannelId> = entries.iter().map(|entry| entry.channel.id).collect();
        let mut orphans: Vec<&Channel> = channels
            .iter()
            .copied()
            .filter(|channel| !placed.contains(&channel.id))
            .collect();
        orphans.sort_by_key(sort_key);
        entries.extend(
            orphans
                .into_iter()
                .map(|channel| ChannelEntry { channel, depth: 0 }),
        );
        entries
    }

    pub fn private_channels(&self) -> Vec<&Channel> {
        let mut channels: Vec<&Channel> = self
            .channels
            .values()
            .filter(|channel| channel.kind.is_private())
            .collect();
        channels.sort_by(|a, b| {
            let a_key = a.last_message_id.map_or(a.id.get(), |id| id.get());
            let b_key = b.last_message_id.map_or(b.id.get(), |id| id.get());
            b_key.cmp(&a_key)
        });
        channels
    }

    pub fn recipients<'a>(&'a self, channel: &'a Channel) -> Vec<&'a User> {
        if !channel.recipients.is_empty() {
            return channel.recipients.iter().collect();
        }
        channel
            .recipient_ids
            .iter()
            .filter_map(|id| self.users.get(id))
            .collect()
    }

    pub fn channel_label(&self, channel: &Channel) -> String {
        if let Some(name) = channel.name.as_deref().filter(|name| !name.is_empty()) {
            return name.to_owned();
        }
        let names: Vec<&str> = self
            .recipients(channel)
            .into_iter()
            .map(User::display_name)
            .collect();
        if names.is_empty() {
            format!("channel {}", channel.id)
        } else {
            names.join(", ")
        }
    }

    pub fn typing(&self, channel: ChannelId, now: Instant) -> Vec<&User> {
        self.typing
            .get(&channel)
            .map(|typers| {
                typers
                    .iter()
                    .filter(|(_, until)| *until > now)
                    .filter_map(|(id, _)| self.users.get(id))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn apply(&mut self, event: &Event) {
        self.version = self.version.wrapping_add(1);
        match event {
            Event::Ready(ready) => self.ready(ready),
            Event::Resumed => {}
            Event::GuildCreate(guild) => self.insert_guild(guild),
            Event::GuildUpdate(guild) => {
                if let Some(info) = self.guilds.get_mut(&guild.id) {
                    info.name.clone_from(&guild.name);
                    info.icon.clone_from(&guild.icon);
                    if guild.owner_id.is_some() {
                        info.owner_id = guild.owner_id;
                    }
                    if !guild.roles.is_empty() {
                        info.roles.clone_from(&guild.roles);
                    }
                } else {
                    self.insert_guild(guild);
                }
            }
            Event::GuildDelete { id, unavailable } => {
                if *unavailable {
                    if let Some(info) = self.guilds.get_mut(id) {
                        info.unavailable = true;
                    }
                } else {
                    self.remove_guild(*id);
                }
            }
            Event::GuildMemberUpdate(update) => {
                if self.me.as_ref().is_some_and(|me| me.id == update.user.id)
                    && let Some(info) = self.guilds.get_mut(&update.guild_id)
                {
                    info.my_roles = Some(update.roles.clone());
                }
            }
            Event::GuildRoleCreate(change) | Event::GuildRoleUpdate(change) => {
                if let Some(info) = self.guilds.get_mut(&change.guild_id) {
                    info.roles.retain(|role| role.id != change.role.id);
                    info.roles.push(change.role.clone());
                }
            }
            Event::GuildRoleDelete(delete) => {
                if let Some(info) = self.guilds.get_mut(&delete.guild_id) {
                    info.roles.retain(|role| role.id != delete.role_id);
                }
            }
            Event::ChannelCreate(channel) | Event::ChannelUpdate(channel) => {
                self.insert_channel(channel.as_ref().clone());
            }
            Event::ChannelDelete(channel) => self.remove_channel(channel.id),
            Event::MessageCreate(message) => self.insert_message(message.as_ref().clone()),
            Event::MessageUpdate(update) => {
                if let Some(entry) =
                    self.messages
                        .get_mut(&update.channel_id)
                        .and_then(|messages| {
                            let index = messages.position(update.id).ok()?;
                            messages.entries.get_mut(index)
                        })
                {
                    update.as_ref().clone().apply(&mut entry.message);
                }
            }
            Event::ReactionAdd(change) => self.react(change, true),
            Event::ReactionRemove(change) => self.react(change, false),
            Event::ReactionRemoveAll(change) => {
                if let Some(entry) = self.message_mut(change.channel_id, change.message_id) {
                    match &change.emoji {
                        Some(emoji) => entry
                            .message
                            .reactions
                            .retain(|reaction| !reaction.emoji.same(emoji)),
                        None => entry.message.reactions.clear(),
                    }
                }
            }
            Event::MessageAck(ack) => {
                self.read.insert(
                    ack.channel_id,
                    ReadMark {
                        last_read: Some(ack.message_id),
                        mentions: ack.mention_count.unwrap_or_default(),
                    },
                );
            }
            Event::MessageDelete(delete) => {
                if let Some(messages) = self.messages.get_mut(&delete.channel_id) {
                    messages.remove(delete.id);
                }
            }
            Event::TypingStart(typing) => {
                if self.me.as_ref().is_some_and(|me| me.id == typing.user_id) {
                    return;
                }
                let typers = self.typing.entry(typing.channel_id).or_default();
                typers.retain(|(id, _)| *id != typing.user_id);
                typers.push((typing.user_id, Instant::now() + TYPING_TIMEOUT));
            }
            Event::PresenceUpdate(presence) => {
                self.presences
                    .insert(presence.user.id, presence.as_ref().clone());
            }
            Event::Unknown { name, data } => {
                if name == "READY_SUPPLEMENTAL" {
                    self.ready_supplemental(data);
                }
            }
        }
    }

    pub fn merge_history(
        &mut self,
        channel: ChannelId,
        messages: Vec<Message>,
        reached_start: bool,
    ) {
        self.version = self.version.wrapping_add(1);
        for message in &messages {
            self.users.insert(message.author.id, message.author.clone());
        }
        let entry = self.messages.entry(channel).or_default();
        entry.history_loaded = true;
        entry.reached_start |= reached_start;
        for message in messages {
            if entry.position(message.id).is_err() {
                entry.upsert(message, MessageState::Sent);
            }
        }
    }

    pub fn add_pending(&mut self, channel: ChannelId, nonce: MessageId, content: String) -> bool {
        let Some(me) = self.me.clone() else {
            return false;
        };
        self.version = self.version.wrapping_add(1);
        let guild_id = self.channels.get(&channel).and_then(|c| c.guild_id);
        let message = Message {
            id: nonce,
            channel_id: channel,
            guild_id,
            author: me,
            content,
            timestamp: String::new(),
            edited_timestamp: None,
            attachments: Vec::new(),
            embeds: Vec::new(),
            mentions: Vec::new(),
            mention_everyone: false,
            kind: 0,
            nonce: Some(serde_json::Value::String(nonce.to_string())),
            referenced_message: None,
            flags: 0,
            reactions: Vec::new(),
        };
        self.messages
            .entry(channel)
            .or_default()
            .upsert(message, MessageState::Pending);
        true
    }

    pub fn fail_pending(&mut self, channel: ChannelId, nonce: MessageId, error: String) {
        self.version = self.version.wrapping_add(1);
        if let Some(entry) = self.messages.get_mut(&channel).and_then(|messages| {
            let index = messages.position(nonce).ok()?;
            messages.entries.get_mut(index)
        }) && entry.state == MessageState::Pending
        {
            entry.state = MessageState::Failed(error);
        }
    }

    pub fn remove_message(&mut self, channel: ChannelId, message: MessageId) {
        if let Some(messages) = self.messages.get_mut(&channel) {
            messages.remove(message);
            self.version = self.version.wrapping_add(1);
        }
    }

    pub fn confirm_sent(&mut self, message: Message) {
        self.insert_message(message);
        self.version = self.version.wrapping_add(1);
    }

    fn ready(&mut self, ready: &Ready) {
        let version = self.version;
        *self = Self {
            version,
            ..Self::default()
        };
        self.me = Some(ready.user.clone());
        self.users.insert(ready.user.id, ready.user.clone());
        for user in &ready.users {
            self.users.insert(user.id, user.clone());
        }
        for guild in &ready.guilds {
            self.insert_guild(guild);
        }
        for (guild, members) in ready.guilds.iter().zip(&ready.merged_members) {
            if let Some(roles) = find_roles(members, ready.user.id)
                && let Some(info) = self.guilds.get_mut(&guild.id)
            {
                info.my_roles = Some(roles);
            }
        }
        for channel in &ready.private_channels {
            self.insert_channel(channel.clone());
        }
        for presence in &ready.presences {
            self.presences.insert(presence.user.id, presence.clone());
        }
        for entry in &ready.read_state.0 {
            if let Some(channel) = entry.channel() {
                self.read.insert(
                    channel,
                    ReadMark {
                        last_read: entry.last_message_id,
                        mentions: entry.mention_count.unwrap_or_default(),
                    },
                );
            }
        }
        for settings in &ready.user_guild_settings.0 {
            if let Some(guild) = settings.guild_id
                && settings.muted
            {
                self.muted_guilds.insert(guild);
            }
            for channel in &settings.channel_overrides {
                if channel.muted {
                    self.muted_channels.insert(channel.channel_id);
                }
            }
        }
    }

    fn ready_supplemental(&mut self, data: &RawValue) {
        #[derive(serde::Deserialize)]
        struct Merged {
            user_id: UserId,
            status: Status,
            #[serde(default)]
            client_status: ClientStatus,
            #[serde(default)]
            activities: Vec<serde_json::Value>,
        }
        #[derive(serde::Deserialize)]
        struct MergedPresences {
            #[serde(default)]
            friends: Vec<Merged>,
        }
        #[derive(serde::Deserialize)]
        struct Supplemental {
            #[serde(default)]
            merged_presences: Option<MergedPresences>,
        }
        let Ok(supplemental) = serde_json::from_str::<Supplemental>(data.get()) else {
            return;
        };
        for friend in supplemental
            .merged_presences
            .map(|merged| merged.friends)
            .unwrap_or_default()
        {
            self.presences.insert(
                friend.user_id,
                Presence {
                    user: PresenceUser { id: friend.user_id },
                    status: friend.status,
                    client_status: friend.client_status,
                    activities: friend.activities,
                    guild_id: None,
                },
            );
        }
    }

    fn insert_guild(&mut self, guild: &Guild) {
        if !self.guild_order.contains(&guild.id) {
            self.guild_order.push(guild.id);
        }
        let channels = guild
            .channels
            .iter()
            .chain(&guild.threads)
            .map(|channel| channel.id)
            .collect();
        let me = self.me.as_ref().map(|me| me.id);
        let my_roles = me
            .and_then(|me| find_roles(&guild.members, me))
            .or_else(|| {
                self.guilds
                    .get(&guild.id)
                    .and_then(|info| info.my_roles.clone())
            });
        let previous = self.guilds.insert(
            guild.id,
            GuildInfo {
                id: guild.id,
                name: guild.name.clone(),
                icon: guild.icon.clone(),
                unavailable: guild.unavailable,
                owner_id: guild.owner_id,
                roles: guild.roles.clone(),
                my_roles,
                channels,
            },
        );
        if let Some(previous) = previous {
            for id in previous.channels {
                self.channels.remove(&id);
            }
        }
        for channel in guild.channels.iter().chain(&guild.threads) {
            let mut channel = channel.clone();
            channel.guild_id = Some(guild.id);
            self.channels.insert(channel.id, channel);
        }
    }

    fn remove_guild(&mut self, id: GuildId) {
        self.guild_order.retain(|guild| *guild != id);
        if let Some(info) = self.guilds.remove(&id) {
            for channel in info.channels {
                self.channels.remove(&channel);
                self.messages.remove(&channel);
            }
        }
    }

    fn insert_channel(&mut self, channel: Channel) {
        for user in &channel.recipients {
            self.users.insert(user.id, user.clone());
        }
        if let Some(info) = channel
            .guild_id
            .and_then(|guild| self.guilds.get_mut(&guild))
            && !info.channels.contains(&channel.id)
        {
            info.channels.push(channel.id);
        }
        self.channels.insert(channel.id, channel);
    }

    fn remove_channel(&mut self, id: ChannelId) {
        if let Some(channel) = self.channels.remove(&id)
            && let Some(info) = channel
                .guild_id
                .and_then(|guild| self.guilds.get_mut(&guild))
        {
            info.channels.retain(|channel| *channel != id);
        }
        self.messages.remove(&id);
    }

    fn insert_message(&mut self, message: Message) {
        self.users.insert(message.author.id, message.author.clone());
        self.note_read_state(&message);
        if let Some(channel) = self.channels.get_mut(&message.channel_id) {
            channel.last_message_id = Some(
                channel
                    .last_message_id
                    .map_or(message.id, |last| last.max(message.id)),
            );
        }
        if let Some(typers) = self.typing.get_mut(&message.channel_id) {
            typers.retain(|(id, _)| *id != message.author.id);
        }
        let messages = self.messages.entry(message.channel_id).or_default();
        if let Some(nonce) = message.nonce_str() {
            messages.take_pending(&nonce);
        }
        messages.upsert(message, MessageState::Sent);
    }

    fn message_mut(&mut self, channel: ChannelId, message: MessageId) -> Option<&mut MessageEntry> {
        let messages = self.messages.get_mut(&channel)?;
        let index = messages.position(message).ok()?;
        messages.entries.get_mut(index)
    }

    fn react(&mut self, change: &ReactionChange, added: bool) {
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

    fn note_read_state(&mut self, message: &Message) {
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
        let mentioned = channel.kind.is_private()
            || message.mention_everyone
            || message.mentions.iter().any(|user| user.id == me);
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

fn find_roles(members: &[Member], user: UserId) -> Option<Vec<RoleId>> {
    members
        .iter()
        .find(|member| member.id() == Some(user))
        .map(|member| member.roles.clone())
}

#[cfg(test)]
mod tests;
