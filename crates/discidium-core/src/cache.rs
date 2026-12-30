use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use discidium_http::CommandScope;
use discidium_model::gateway::{Event, ReactionChange, Ready};
use discidium_model::{
    Channel, ChannelId, ChannelKind, ClientStatus, FavoriteGifs, Guild, GuildEmoji, GuildId,
    GuildSticker, Member, Message, MessageId, Permissions, Presence, PresenceUser, Reaction, Role,
    RoleId, Status, StickerItem, User, UserId, UserSettings, Viewer,
};
use serde_json::value::RawValue;

const TYPING_TIMEOUT: Duration = Duration::from_secs(10);
const MESSAGES_PER_CHANNEL: usize = 2_000;
const THREAD_STARTER: u8 = 21;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GuildInfo {
    pub id: GuildId,
    pub name: Option<String>,
    pub icon: Option<String>,
    pub unavailable: bool,
    pub owner_id: Option<UserId>,
    pub features: Vec<String>,
    pub roles: Vec<Role>,
    pub emojis: Vec<GuildEmoji>,
    pub stickers: Vec<GuildSticker>,
    #[serde(default)]
    premium_tier: u8,
    member_count: Option<u32>,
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
    pub(crate) reactors: Vec<reactions::Reactors>,
}

impl MessageEntry {
    fn new(message: Message, state: MessageState) -> Self {
        Self {
            message,
            state,
            reactors: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct MessageRows(Arc<VecDeque<MessageEntry>>);

impl std::ops::Deref for MessageRows {
    type Target = VecDeque<MessageEntry>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for MessageRows {
    fn deref_mut(&mut self) -> &mut Self::Target {
        Arc::make_mut(&mut self.0)
    }
}

impl IntoIterator for MessageRows {
    type Item = MessageEntry;
    type IntoIter = std::collections::vec_deque::IntoIter<MessageEntry>;

    fn into_iter(self) -> Self::IntoIter {
        Arc::unwrap_or_clone(self.0).into_iter()
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Messages {
    entries: MessageRows,
    pub history_loaded: bool,
    refresh_through: Option<recent::Refresh>,
    pub reached_start: bool,
    #[serde(skip)]
    pub detached: bool,
}

impl Messages {
    pub fn entries(&self) -> &VecDeque<MessageEntry> {
        &self.entries
    }

    pub fn oldest_sent(&self) -> Option<MessageId> {
        self.entries
            .iter()
            .find(|entry| entry.state == MessageState::Sent)
            .map(|entry| entry.message.id)
    }

    fn position(&self, id: MessageId) -> Result<usize, usize> {
        if self.entries.back().is_none_or(|last| last.message.id < id) {
            return Err(self.entries.len());
        }
        if self
            .entries
            .front()
            .is_some_and(|first| first.message.id > id)
        {
            return Err(0);
        }
        self.entries
            .binary_search_by_key(&id, |entry| entry.message.id)
    }

    fn get_mut(&mut self, id: MessageId) -> Option<&mut MessageEntry> {
        let index = self.position(id).ok()?;
        self.entries.get_mut(index)
    }

    pub fn get(&self, id: MessageId) -> Option<&MessageEntry> {
        let index = self.position(id).ok()?;
        self.entries.get(index)
    }

    fn upsert(&mut self, message: Message, state: MessageState) {
        match self.position(message.id) {
            Ok(index) => {
                if let Some(entry) = self.entries.get_mut(index) {
                    entry.message = message;
                    entry.state = state;
                }
            }
            Err(index) => self
                .entries
                .insert(index, MessageEntry::new(message, state)),
        }
        self.trim();
    }

    fn trim(&mut self) {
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
}

#[derive(Clone, Copy, Debug)]
pub struct ChannelEntry<'a> {
    pub channel: &'a Channel,
    pub depth: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct ReadMark {
    last_read: Option<MessageId>,
    mentions: u32,
    flags: Option<u8>,
}

enum PinUpdate {
    Needed,
    Failed,
}

#[derive(Default)]
pub struct Cache {
    me: Option<User>,
    guild_order: Vec<GuildId>,
    guilds: BTreeMap<GuildId, GuildInfo>,
    channels: BTreeMap<ChannelId, Channel>,
    users: BTreeMap<UserId, User>,
    presences: BTreeMap<UserId, Presence>,
    sessions: Option<sessions::Summary>,
    messages: BTreeMap<ChannelId, Messages>,
    previews: VecDeque<(ChannelId, Vec<MessageId>)>,
    waiting_chats: BTreeMap<GuildId, BTreeMap<ChannelId, Messages>>,
    waiting_dms: BTreeMap<ChannelId, recent::Direct>,
    restoring_dms: Option<recent::Restoring>,
    loading_history: BTreeMap<ChannelId, recent::Load>,
    unsent: BTreeMap<MessageId, Unsent>,
    typing: BTreeMap<ChannelId, Vec<(UserId, Instant)>>,
    read: BTreeMap<ChannelId, ReadMark>,
    member_lists: BTreeMap<GuildId, members::MemberList>,
    thread_roster: Option<thread_roster::ThreadRoster>,
    waiting_metadata: BTreeMap<GuildId, reconnect::GuildMetadata>,
    member_channels: BTreeMap<GuildId, ChannelId>,
    muted_guilds: BTreeSet<GuildId>,
    muted_channels: BTreeSet<ChannelId>,
    collapsed: BTreeSet<ChannelId>,
    required_action: Option<String>,
    latest_replies: BTreeMap<ChannelId, Message>,
    asked_replies: BTreeMap<ChannelId, reconnect::Fetch>,
    joined_threads: BTreeSet<ChannelId>,
    guild_alerts: BTreeMap<GuildId, (u8, bool)>,
    channel_alerts: BTreeMap<ChannelId, u8>,
    forums: forums::Forums,
    pins: BTreeMap<ChannelId, Vec<Message>>,
    pin_updates: BTreeMap<ChannelId, PinUpdate>,
    voice: BTreeMap<(GuildId, UserId), discidium_model::VoiceState>,
    calls: calls::Calls,
    relationships: BTreeMap<UserId, discidium_model::RelationshipKind>,
    profiles: profiles::Profiles,
    commands: BTreeMap<CommandScope, Vec<AppCommand>>,
    guild_members: BTreeMap<(GuildId, UserId), GuildMember>,
    settings: UserSettings,
    favorite_gifs: Option<FavoriteGifs>,
    emoji_uses: emoji_uses::Counter,
    sticker_packs: stickers::Packs,
    notes: BTreeMap<UserId, String>,
    asked_notes: BTreeMap<UserId, reconnect::Fetch>,
    bot_access: Option<BotAccess>,
    asked_members: BTreeSet<GuildId>,
    servers: servers::Servers,
    cooldowns: BTreeMap<ChannelId, (MessageId, u64)>,
    version: u64,
    activity_version: u64,
    own_activity_version: u64,
    own_activities: Vec<serde_json::Value>,
}

impl Cache {
    pub const fn version(&self) -> u64 {
        self.version.wrapping_add(self.activity_version)
    }

    pub const fn offline_revision(&self) -> u64 {
        self.version
    }

    pub const fn me(&self) -> Option<&User> {
        self.me.as_ref()
    }

    pub fn set_custom_status(&mut self, text: Option<String>) {
        self.version = self.version.wrapping_add(1);
        self.settings.custom_status = text;
        self.settings.custom_status_expires_ms = None;
    }

    pub fn saved_status(&self) -> Option<Status> {
        let ended = self
            .status_ends_ms()
            .is_some_and(|ends| ends <= crate::session::now_ms());
        if ended {
            Some(Status::Online)
        } else {
            self.settings.status
        }
    }

    pub const fn status_ends_ms(&self) -> Option<u64> {
        self.settings.status_expires_ms
    }

    pub fn set_saved_status(&mut self, status: Status, ends_ms: Option<u64>) {
        self.version = self.version.wrapping_add(1);
        self.settings.status = Some(status);
        self.settings.status_expires_ms = ends_ms;
    }

    pub fn set_settings(&mut self, settings: UserSettings) {
        self.version = self.version.wrapping_add(1);
        self.settings = settings;
    }

    pub const fn settings(&self) -> &UserSettings {
        &self.settings
    }

    pub fn required_action(&self) -> Option<&str> {
        self.required_action.as_deref()
    }

    pub fn is_collapsed(&self, category: ChannelId) -> bool {
        self.collapsed.contains(&category)
    }

    pub fn set_collapsed(&mut self, category: ChannelId, collapsed: bool) {
        self.version = self.version.wrapping_add(1);
        if collapsed {
            self.collapsed.insert(category);
        } else {
            self.collapsed.remove(&category);
        }
    }

    pub fn custom_status(&self) -> Option<&str> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| {
                u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
            });
        if self
            .settings
            .custom_status_expires_ms
            .is_some_and(|expires| expires <= now)
        {
            return None;
        }
        self.settings.custom_status.as_deref()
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
        let history = self.messages.get(&channel)?;
        if history.needs_refresh()
            && self
                .channel(channel)
                .is_none_or(|info| !info.kind.is_private() && !self.can_view(info))
        {
            return None;
        }
        if self.previews.iter().any(|(id, _)| *id == channel) && !self.can_preview(channel) {
            return None;
        }
        Some(history)
    }

    pub fn direct_channel(&self, user: UserId) -> Option<ChannelId> {
        self.channels
            .values()
            .find(|channel| {
                channel.kind == ChannelKind::Dm
                    && self
                        .only_recipient(channel)
                        .is_some_and(|only| only.id == user)
            })
            .map(|channel| channel.id)
    }

    fn recipient_iter<'a>(&'a self, channel: &'a Channel) -> impl Iterator<Item = &'a User> {
        let ids = if channel.recipients.is_empty() {
            channel.recipient_ids.as_slice()
        } else {
            &[]
        };
        channel
            .recipients
            .iter()
            .chain(ids.iter().filter_map(|id| self.users.get(id)))
    }

    pub fn recipients<'a>(&'a self, channel: &'a Channel) -> Vec<&'a User> {
        self.recipient_iter(channel).collect()
    }

    pub fn only_recipient<'a>(&'a self, channel: &'a Channel) -> Option<&'a User> {
        let mut users = self.recipient_iter(channel);
        let first = users.next()?;
        users.next().is_none().then_some(first)
    }

    pub fn channel_label(&self, channel: &Channel) -> String {
        if let Some(name) = channel.name.as_deref().filter(|name| !name.is_empty()) {
            return name.to_owned();
        }
        let mut names = self.recipient_iter(channel).map(User::display_name);
        let Some(first) = names.next() else {
            return format!("channel {}", channel.id);
        };
        let mut label = first.to_owned();
        for name in names {
            label.push_str(", ");
            label.push_str(name);
        }
        label
    }

    fn active_typers(
        &self,
        channel: ChannelId,
        now: Instant,
    ) -> impl Iterator<Item = (&User, Instant)> {
        self.typing
            .get(&channel)
            .into_iter()
            .flatten()
            .filter(move |(id, until)| *until > now && !self.is_blocked(*id))
            .filter_map(|(id, until)| Some((self.users.get(id)?, *until)))
    }

    pub fn typing(&self, channel: ChannelId, now: Instant) -> Vec<&User> {
        self.active_typers(channel, now)
            .map(|(user, _)| user)
            .collect()
    }

    pub fn typing_expires(&self, channel: ChannelId, now: Instant) -> Option<Instant> {
        self.active_typers(channel, now)
            .map(|(_, until)| until)
            .min()
    }

    pub fn apply(&mut self, event: &Event) {
        let transient = matches!(
            event,
            Event::TypingStart(_)
                | Event::PresenceUpdate(_)
                | Event::SessionsReplace(_)
                | Event::Resumed
                | Event::VoiceServerUpdate(_)
                | Event::Stream(_)
                | Event::CallCreate(_)
                | Event::CallUpdate(_)
                | Event::CallDelete(_)
        ) || matches!(event, Event::VoiceStateUpdate(state) if state.member.is_none())
            || matches!(event, Event::Unknown { name, .. } if name != "READY_SUPPLEMENTAL");
        if transient {
            self.activity_version = self.activity_version.wrapping_add(1);
        } else {
            self.version = self.version.wrapping_add(1);
        }
        match event {
            Event::Ready(ready) => self.ready(ready),
            Event::Resumed => {}
            Event::GuildCreate(guild) => self.insert_guild(guild),
            Event::GuildUpdate(guild) => {
                if let Some(info) = self.guilds.get_mut(&guild.id) {
                    info.name.clone_from(&guild.name);
                    info.icon.clone_from(&guild.icon);
                    info.features.clone_from(&guild.features);
                    if let Some(tier) = guild.premium_tier {
                        info.premium_tier = tier;
                    }
                    if guild.owner_id.is_some() {
                        info.owner_id = guild.owner_id;
                    }
                    if !guild.roles.is_empty() {
                        info.roles.clone_from(&guild.roles);
                    }
                    if !guild.emojis.is_empty() {
                        info.emojis.clone_from(&guild.emojis);
                    }
                    if !guild.stickers.is_empty() {
                        info.stickers.clone_from(&guild.stickers);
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
            Event::GuildMemberAdd(update) | Event::GuildMemberUpdate(update) => {
                self.users.insert(update.user.id, update.user.clone());
                self.guild_members.insert(
                    (update.guild_id, update.user.id),
                    GuildMember {
                        nick: update.nick.clone(),
                        roles: update.roles.clone(),
                    },
                );
                if self.me.as_ref().is_some_and(|me| me.id == update.user.id)
                    && let Some(info) = self.guilds.get_mut(&update.guild_id)
                {
                    info.my_roles = Some(update.roles.clone());
                }
                self.note_time_out(
                    update.guild_id,
                    update.user.id,
                    update.communication_disabled_until.as_ref(),
                );
                self.build_member_list(update.guild_id);
            }
            Event::GuildMemberRemove(removed) => {
                self.guild_members
                    .remove(&(removed.guild_id, removed.user.id));
                self.profiles.left_server(removed.user.id, removed.guild_id);
                self.forget_list_member(removed.guild_id, removed.user.id);
                self.build_member_list(removed.guild_id);
            }
            Event::GuildMembersChunk(chunk) => self.add_members(chunk),
            Event::GuildRoleCreate(change) | Event::GuildRoleUpdate(change) => {
                if let Some(info) = self.guilds.get_mut(&change.guild_id) {
                    info.roles.retain(|role| role.id != change.role.id);
                    info.roles.push(change.role.clone());
                }
                self.build_member_list(change.guild_id);
            }
            Event::GuildBanAdd(ban) => self.ban_changed(ban.guild_id, &ban.user, true),
            Event::GuildBanRemove(ban) => self.ban_changed(ban.guild_id, &ban.user, false),
            Event::InviteCreate(invite) => self.add_invite(invite),
            Event::InviteDelete(invite) => {
                if let Some(guild) = invite.guild_id {
                    self.remove_invite(guild, &invite.code);
                }
            }
            Event::GuildRoleDelete(delete) => {
                if let Some(info) = self.guilds.get_mut(&delete.guild_id) {
                    info.roles.retain(|role| role.id != delete.role_id);
                }
                self.build_member_list(delete.guild_id);
            }
            Event::ChannelCreate(channel) | Event::ChannelUpdate(channel) => {
                self.insert_channel(channel.as_ref().clone());
            }
            Event::ChannelDelete(channel) | Event::ThreadDelete(channel) => {
                self.remove_channel(channel.id);
            }
            Event::ThreadCreate(thread) => {
                if self
                    .me
                    .as_ref()
                    .is_some_and(|me| Some(me.id) == thread.owner_id)
                {
                    self.joined_threads.insert(thread.id);
                }
                self.insert_thread(thread.as_ref().clone());
            }
            Event::ThreadUpdate(thread) => self.insert_thread(thread.as_ref().clone()),
            Event::ThreadListSync(sync) => self.sync_threads(sync),
            Event::ThreadMemberUpdate(member) => self.note_thread_member(member, None),
            Event::ThreadMemberListUpdate(update) => self.sync_thread_roster(update),
            Event::ThreadMembersUpdate(update) => self.update_thread_members(update),
            Event::RelationshipAdd(relationship) | Event::RelationshipUpdate(relationship) => {
                self.set_relationship(relationship);
                if relationship.kind != discidium_model::RelationshipKind::Friend {
                    self.profiles.unfriended(relationship.id);
                }
            }
            Event::RelationshipRemove(relationship) => {
                self.relationships.remove(&relationship.id);
                self.profiles.unfriended(relationship.id);
            }
            Event::GuildSettingsUpdate(settings) => self.apply_guild_settings(settings),
            Event::ChannelPinsUpdate(update) => {
                self.pin_updates
                    .insert(update.channel_id, PinUpdate::Needed);
            }
            Event::RecipientAdd(change) => {
                self.users.insert(change.user.id, change.user.clone());
                if let Some(channel) = self.channels.get_mut(&change.channel_id) {
                    fill_recipients(channel, &self.users);
                    channel.recipients.retain(|user| user.id != change.user.id);
                    channel.recipients.push(change.user.clone());
                }
            }
            Event::RecipientRemove(change) => {
                if let Some(channel) = self.channels.get_mut(&change.channel_id) {
                    fill_recipients(channel, &self.users);
                    channel.recipients.retain(|user| user.id != change.user.id);
                }
            }
            Event::NoteUpdate(update) => {
                self.set_note(update.id, update.note.clone());
            }
            Event::VoiceServerUpdate(_) | Event::Stream(_) => {}
            Event::VoiceStateUpdate(state) => {
                if let Some(guild) = state.guild_id {
                    self.left_call_for_server(state);
                    self.set_voice_state(guild, state);
                } else {
                    self.set_call_voice(state);
                }
            }
            Event::CallCreate(update) | Event::CallUpdate(update) => self.update_call(update),
            Event::CallDelete(delete) => self.end_call(*delete),
            Event::GuildEmojisUpdate(update) => {
                if let Some(info) = self.guilds.get_mut(&update.guild_id) {
                    info.emojis.clone_from(&update.emojis);
                }
            }
            Event::GuildStickersUpdate(update) => {
                if let Some(info) = self.guilds.get_mut(&update.guild_id) {
                    info.stickers.clone_from(&update.stickers);
                }
            }
            Event::UserSettingsProtoUpdate(update) => {
                if update.settings.kind == favorites::FRECENCY_SETTINGS {
                    self.update_frecency(update);
                } else if update.settings.kind == 1
                    && let Some(settings) = UserSettings::from_proto(&update.settings.proto)
                {
                    if update.partial {
                        if settings.folders.is_some() {
                            self.settings.folders.clone_from(&settings.folders);
                        }
                        self.settings.take_status(settings);
                    } else {
                        self.settings = settings;
                    }
                }
            }
            Event::MessageCreate(message) => self.insert_message(message.as_ref().clone()),
            Event::MessageUpdate(update) => {
                self.record_update(update);
                if let Some(entry) = self
                    .messages
                    .get_mut(&update.channel_id)
                    .and_then(|messages| messages.get_mut(update.id))
                {
                    update.as_ref().clone().apply(&mut entry.message);
                }
                if let Some(latest) = self
                    .latest_replies
                    .get_mut(&update.channel_id)
                    .filter(|latest| latest.id == update.id)
                {
                    update.as_ref().clone().apply(latest);
                }
            }
            Event::PollVote { vote, added } => {
                let mine = self.me.as_ref().is_some_and(|me| me.id == vote.user_id);
                if let Some(poll) = self
                    .messages
                    .get_mut(&vote.channel_id)
                    .and_then(|messages| messages.get_mut(vote.message_id))
                    .and_then(|entry| entry.message.poll.as_mut())
                {
                    poll.vote(vote.answer_id, *added, mine);
                }
            }
            Event::ReactionAdd(change) => {
                if let Some(member) = &change.member
                    && let Some(guild) = self
                        .channels
                        .get(&change.channel_id)
                        .and_then(|channel| channel.guild_id)
                {
                    self.remember_guild_member(guild, member);
                }
                self.react(change, true);
            }
            Event::ReactionAddMany(batch) => {
                for reaction in &batch.reactions {
                    for user in &reaction.users {
                        self.react(
                            &ReactionChange {
                                channel_id: batch.channel_id,
                                message_id: batch.message_id,
                                user_id: Some(*user),
                                member: None,
                                emoji: Some(reaction.emoji.clone()),
                                kind: 0,
                            },
                            true,
                        );
                    }
                }
            }
            Event::ReactionRemove(change) => self.react(change, false),
            Event::ReactionRemoveAll(change) => {
                if let Some(entry) = self.message_mut(change.channel_id, change.message_id) {
                    entry.forget_reactors(change.emoji.as_ref());
                    match &change.emoji {
                        Some(emoji) => entry
                            .message
                            .reactions
                            .retain(|reaction| !reaction.emoji.same(emoji)),
                        None => entry.message.reactions.clear(),
                    }
                }
            }
            Event::MemberListUpdate(update) => self.apply_member_list(update),
            Event::MessageAck(ack) => {
                let mark = self.read.entry(ack.channel_id).or_default();
                mark.last_read = Some(ack.message_id);
                mark.mentions = ack.mention_count.unwrap_or_default();
            }
            Event::MessageDelete(delete) => self.deleted(delete.channel_id, delete.id),
            Event::MessageDeleteBulk(delete) => {
                for id in &delete.ids {
                    self.deleted(delete.channel_id, *id);
                }
            }
            Event::TypingStart(typing) => {
                if self.me.as_ref().is_some_and(|me| me.id == typing.user_id) {
                    return;
                }
                let typers = self.typing.entry(typing.channel_id).or_default();
                let now = Instant::now();
                typers.retain(|(id, until)| *id != typing.user_id && *until > now);
                typers.push((typing.user_id, now + TYPING_TIMEOUT));
            }
            Event::SessionsReplace(sessions) => self.own_sessions(sessions),
            Event::PresenceUpdate(presence) => {
                self.apply_presence_update(presence);
            }
            Event::PassiveUpdate(update) => self.apply_passive_update(update),
            Event::UserUpdate(user) => {
                let mut user = user.as_ref().clone();
                let before = self.me.as_ref();
                user.bot |= before.is_some_and(|me| me.bot);
                if before.is_some_and(|me| {
                    (&me.banner, me.accent_color) != (&user.banner, user.accent_color)
                }) {
                    self.profiles.account_changed(user.id);
                }
                self.users.insert(user.id, user.clone());
                self.me = Some(user);
            }
            Event::RequiredAction(update) => {
                self.required_action.clone_from(&update.required_action);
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
        mut messages: Vec<Message>,
        reached_start: bool,
    ) {
        self.version = self.version.wrapping_add(1);
        self.take_threads(channel, &mut messages);
        for message in &messages {
            self.remember_author(message);
        }

        if !self
            .messages
            .get(&channel)
            .is_some_and(|history| history.history_loaded)
        {
            self.discard_stale_reply(channel);
        }
        if let Some(newest) = messages.iter().max_by_key(|message| message.id) {
            self.note_reply(newest);
        }
        let entry = self.messages.entry(channel).or_default();
        entry.replace_stale(&messages, reached_start);
        let paging_back = entry.history_loaded;
        entry.history_loaded = true;
        entry.reached_start |= reached_start;
        for message in messages {
            if let Err(index) = entry.position(message.id) {
                entry
                    .entries
                    .insert(index, MessageEntry::new(message, MessageState::Sent));
            }
        }
        if paging_back && entry.entries.len() > MESSAGES_PER_CHANNEL {
            entry.entries.truncate(MESSAGES_PER_CHANNEL);
            entry.detached = true;
        } else {
            entry.trim();
        }
    }

    pub fn show_around(&mut self, channel: ChannelId, mut messages: Vec<Message>) {
        self.version = self.version.wrapping_add(1);
        self.take_threads(channel, &mut messages);
        for message in &messages {
            self.remember_author(message);
        }
        let mut window = Messages {
            history_loaded: true,
            detached: true,
            ..Messages::default()
        };
        for message in messages {
            window.upsert(message, MessageState::Sent);
        }
        let latest = self.channels.get(&channel).and_then(|c| c.last_message_id);
        let newest = window.entries.back().map(|entry| entry.message.id);
        window.detached = latest.is_some_and(|latest| newest.is_none_or(|newest| newest < latest));
        self.messages.insert(channel, window);
        self.show_all_unsent(Some(channel));
    }

    pub fn reset_messages(&mut self, channel: ChannelId) {
        self.loading_history.remove(&channel);
        self.take_preview(channel);
        self.version = self.version.wrapping_add(1);
        self.messages.remove(&channel);
        self.show_all_unsent(Some(channel));
    }

    pub fn set_my_votes(&mut self, channel: ChannelId, message: MessageId, answers: &[u32]) {
        if let Some(poll) = self
            .messages
            .get_mut(&channel)
            .and_then(|messages| messages.get_mut(message))
            .and_then(|entry| entry.message.poll.as_mut())
        {
            poll.set_my_votes(answers);
            self.version = self.version.wrapping_add(1);
        }
    }

    pub fn remove_message(&mut self, channel: ChannelId, message: MessageId) {
        self.deleted(channel, message);
        self.version = self.version.wrapping_add(1);
    }

    pub fn pins(&self, channel: ChannelId) -> Option<&[Message]> {
        self.pins.get(&channel).map(Vec::as_slice)
    }

    pub fn pins_need_refresh(&self, channel: ChannelId) -> bool {
        matches!(self.pin_updates.get(&channel), Some(PinUpdate::Needed))
    }

    pub fn pins_failed(&self, channel: ChannelId) -> bool {
        matches!(self.pin_updates.get(&channel), Some(PinUpdate::Failed))
    }

    pub(crate) fn start_pins(&mut self, channel: ChannelId) {
        if matches!(self.pin_updates.remove(&channel), Some(PinUpdate::Failed)) {
            self.activity_version = self.activity_version.wrapping_add(1);
        }
    }

    pub(crate) fn fail_pins(&mut self, channel: ChannelId, lost_access: bool) {
        self.pin_updates.insert(channel, PinUpdate::Failed);
        if lost_access && self.pins.remove(&channel).is_some() {
            self.version = self.version.wrapping_add(1);
        } else {
            self.activity_version = self.activity_version.wrapping_add(1);
        }
    }

    pub fn commands(&self, channel: ChannelId) -> impl Iterator<Item = &AppCommand> {
        let here = self.command_scope(channel);
        [Some(here), Some(CommandScope::User)]
            .into_iter()
            .flatten()
            .filter_map(|scope| self.commands.get(&scope))
            .flatten()
    }

    pub fn command_scope(&self, channel: ChannelId) -> CommandScope {
        self.channels
            .get(&channel)
            .and_then(|channel| channel.guild_id)
            .map_or(CommandScope::Channel(channel), CommandScope::Guild)
    }

    pub fn set_commands(&mut self, scope: CommandScope, commands: Vec<AppCommand>) {
        self.version = self.version.wrapping_add(1);
        self.commands.insert(scope, commands);
    }

    pub fn find_users(&self, guild: Option<GuildId>, name: &str) -> Vec<&User> {
        let wanted = name.trim_start_matches('@').to_lowercase();
        let here: Vec<&User> = self
            .users
            .values()
            .filter(|user| {
                guild.is_none_or(|guild| self.guild_members.contains_key(&(guild, user.id)))
            })
            .collect();
        let by_username: Vec<&User> = here
            .iter()
            .copied()
            .filter(|user| user.username.to_lowercase() == wanted)
            .collect();
        if name.starts_with('@') && by_username.len() == 1 {
            return by_username;
        }
        here.into_iter()
            .filter(|user| {
                let nick = guild.and_then(|guild| self.nickname(guild, user.id));
                user.username.to_lowercase() == wanted
                    || nick.unwrap_or_else(|| user.display_name()).to_lowercase() == wanted
            })
            .collect()
    }

    pub fn set_pins(&mut self, channel: ChannelId, messages: Vec<Message>) {
        self.version = self.version.wrapping_add(1);
        for message in &messages {
            self.remember_author(message);
        }
        self.pins.insert(channel, messages);
    }

    pub fn confirm_sent(&mut self, message: Message) {
        self.insert_message(message);
        self.version = self.version.wrapping_add(1);
    }

    fn ready(&mut self, ready: &Ready) {
        let version = self.version;
        let activity_version = self.activity_version;
        let emoji_uses = std::mem::take(&mut self.emoji_uses).after_reconnect(ready.user.bot);
        let sticker_packs = std::mem::take(&mut self.sticker_packs);
        let unsent = std::mem::take(&mut self.unsent);
        let same_account = self.me.as_ref().is_some_and(|me| me.id == ready.user.id);
        let metadata = (same_account
            && self.me().is_some_and(|me| me.bot == ready.user.bot)
            && ready.required_action.is_none())
        .then(|| self.take_metadata());
        let pins = std::mem::take(&mut self.pins);
        let chats = if same_account {
            self.take_chats()
        } else {
            Vec::new()
        };
        let (profiles, forums) = if same_account {
            (
                std::mem::take(&mut self.profiles).after_reconnect(),
                self.keep_forums(None).after_reconnect(),
            )
        } else {
            (profiles::Profiles::default(), forums::KeptForums::default())
        };
        let own_settings = if ready.user.bot {
            std::mem::take(&mut self.settings)
        } else {
            UserSettings::default()
        };
        *self = Self {
            version,
            activity_version,
            own_activity_version: self.own_activity_version.wrapping_add(1),
            emoji_uses,
            sticker_packs,
            unsent,
            profiles,
            bot_access: self.bot_access,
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
            for member in members {
                self.remember_guild_member(guild.id, member);
            }
            if let Some(roles) = find_roles(members, ready.user.id)
                && let Some(info) = self.guilds.get_mut(&guild.id)
            {
                info.my_roles = Some(roles);
            }
        }
        for channel in &ready.private_channels {
            self.insert_channel(channel.clone());
        }
        self.remember_presences(&ready.presences, None);
        if let Some(merged) = &ready.merged_presences {
            self.remember_merged_presences(merged);
        }
        if !ready.sessions.is_empty() {
            self.own_sessions(&ready.sessions);
        }
        for entry in &ready.read_state.0 {
            if let Some(channel) = entry.channel() {
                self.read.insert(
                    channel,
                    ReadMark {
                        last_read: entry.last_message_id,
                        mentions: entry.mention_count.unwrap_or_default(),
                        flags: entry.flags,
                    },
                );
            }
        }
        self.settings = ready.settings().unwrap_or(own_settings);
        self.required_action.clone_from(&ready.required_action);
        for relationship in &ready.relationships {
            self.set_relationship(relationship);
        }
        for settings in &ready.user_guild_settings.0 {
            self.apply_guild_settings(settings);
        }
        self.restore_forums(forums);
        self.restore_chats(chats);
        if let Some(metadata) = metadata {
            self.restore_metadata(metadata);
        }
        if same_account {
            self.pins = pins
                .into_iter()
                .filter(|(id, _)| self.can_restore_chat(*id))
                .collect();
        }
        self.show_all_unsent(None);
    }

    fn ready_supplemental(&mut self, data: &RawValue) {
        #[derive(serde::Deserialize)]
        struct SupplementalGuild {
            id: GuildId,
            #[serde(default, deserialize_with = "discidium_model::lenient::vec")]
            voice_states: Vec<discidium_model::VoiceState>,
        }
        #[derive(serde::Deserialize)]
        struct Supplemental {
            #[serde(default)]
            merged_presences: Option<discidium_model::MergedPresences>,
            #[serde(default, deserialize_with = "discidium_model::lenient::vec")]
            guilds: Vec<SupplementalGuild>,
        }
        let Ok(supplemental) = serde_json::from_str::<Supplemental>(data.get()) else {
            return;
        };
        for guild in &supplemental.guilds {
            for state in &guild.voice_states {
                self.set_voice_state(guild.id, state);
            }
        }
        if let Some(merged) = &supplemental.merged_presences {
            self.remember_merged_presences(merged);
        }
    }

    fn insert_guild(&mut self, guild: &Guild) {
        let forums = self.keep_forums(Some(guild.id));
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
                features: guild.features.clone(),
                roles: guild.roles.clone(),
                emojis: guild.emojis.clone(),
                stickers: guild.stickers.clone(),
                premium_tier: guild.premium_tier.unwrap_or_default(),
                member_count: guild.member_count,
                my_roles,
                channels,
            },
        );
        if let Some(previous) = previous {
            for id in previous.channels {
                self.channels.remove(&id);
                self.joined_threads.remove(&id);
            }
        }
        for channel in guild.channels.iter().chain(&guild.threads) {
            let mut channel = channel.clone();
            channel.guild_id = Some(guild.id);
            if let Some(member) = &channel.member {
                self.note_thread_member(member, Some(channel.id));
            }
            if let Some(last) = channel.last_message_id
                && !self.messages.is_empty()
            {
                self.check_latest(channel.id, last);
            }
            let latest = channel.most_recent_message.take();
            self.channels.insert(channel.id, channel);
            if let Some(latest) = latest {
                self.note_reply(&latest);
            }
        }
        self.reset_voice(guild);
        for member in &guild.members {
            self.remember_guild_member(guild.id, member);
        }
        self.remember_presences(&guild.presences, Some(guild.id));
        self.restore_forums(forums);
        self.build_member_list(guild.id);
        self.restore_guild_chats(guild.id);
        self.restore_guild_metadata(guild.id);
    }

    fn remove_guild(&mut self, id: GuildId) {
        self.waiting_chats.remove(&id);
        self.waiting_metadata.remove(&id);
        self.member_lists.remove(&id);
        self.member_channels.remove(&id);
        self.thread_roster.take_if(|roster| roster.guild == id);
        self.asked_members.remove(&id);
        self.guild_order.retain(|guild| *guild != id);
        self.voice.retain(|(guild, _), _| *guild != id);
        self.profiles.forget_server(id);
        self.forums.forget_server(id);
        if let Some(info) = self.guilds.remove(&id) {
            for channel in info.channels {
                self.channels.remove(&channel);
                self.joined_threads.remove(&channel);
                self.clear_reply(channel);
                self.loading_history.remove(&channel);
                self.take_preview(channel);
                self.messages.remove(&channel);
                self.pins.remove(&channel);
                self.pin_updates.remove(&channel);
                self.forget_unsent_in(channel);
            }
        }
    }

    fn insert_channel(&mut self, mut channel: Channel) {
        let latest = channel.most_recent_message.take();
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
        if let Some(member) = &channel.member {
            self.note_thread_member(member, Some(channel.id));
        }
        let id = channel.id;
        self.channels.insert(id, channel);
        self.restore_dm(id);
        if let Some(latest) = latest {
            self.note_reply(&latest);
        }
    }

    fn remove_channel(&mut self, id: ChannelId) {
        self.forget_channel_metadata(id);
        if let Some(channel) = self.channels.remove(&id)
            && let Some(info) = channel
                .guild_id
                .and_then(|guild| self.guilds.get_mut(&guild))
        {
            info.channels.retain(|channel| *channel != id);
        }
        self.forget_dm(id);
        self.loading_history.remove(&id);
        self.take_preview(id);
        self.messages.remove(&id);
        self.pins.remove(&id);
        self.pin_updates.remove(&id);
        self.forget_unsent_in(id);
        self.joined_threads.remove(&id);
        self.thread_roster.take_if(|roster| roster.thread == id);
        self.clear_reply(id);
        self.forums.forget(id);
        self.forget_call(id);
    }

    fn remember_author(&mut self, message: &Message) {
        let author = &message.author;
        self.users
            .entry(author.id)
            .and_modify(|cached| {
                if cached != author {
                    cached.clone_from(author);
                }
            })
            .or_insert_with(|| author.clone());

        let Some(member) = &message.member else {
            return;
        };
        let guild = message.guild_id.or_else(|| {
            self.channels
                .get(&message.channel_id)
                .and_then(|channel| channel.guild_id)
        });
        if let Some(guild) = guild {
            let cached = self.guild_members.entry((guild, author.id)).or_default();
            if cached.nick != member.nick {
                cached.nick.clone_from(&member.nick);
            }
            if cached.roles != member.roles {
                cached.roles.clone_from(&member.roles);
            }
        }
    }

    fn insert_message(&mut self, message: Message) {
        let known = self
            .messages
            .get(&message.channel_id)
            .is_some_and(|history| {
                history
                    .entries
                    .back()
                    .is_some_and(|entry| entry.message.id >= message.id)
                    && history
                        .get(message.id)
                        .is_some_and(|entry| entry.state == MessageState::Sent)
            });
        if let Some(nonce) = message.nonce_str().and_then(|nonce| nonce.parse().ok()) {
            self.take_unsent(nonce);
        }
        if known
            && self
                .channel(message.channel_id)
                .and_then(|channel| channel.last_message_id)
                .is_some_and(|last| last >= message.id)
        {
            return;
        }
        self.open_bot_dm(&message);
        self.remember_author(&message);
        self.note_read_state(&message);
        self.start_cooldown(&message);
        if let Some(channel) = self.channels.get_mut(&message.channel_id)
            && channel.last_message_id.is_none_or(|last| message.id > last)
        {
            channel.last_message_id = Some(message.id);
            if message.kind != THREAD_STARTER
                && let Some(count) = &mut channel.message_count
            {
                *count += 1;
            }
        }
        if let Some(typers) = self.typing.get_mut(&message.channel_id) {
            typers.retain(|(id, _)| *id != message.author.id);
        }
        if known {
            return;
        }
        self.note_reply(&message);
        let messages = self.messages.entry(message.channel_id).or_default();
        let newest = messages.entries.back().map(|entry| entry.message.id);
        if messages.detached && newest.is_some_and(|newest| message.id > newest) {
            return;
        }
        messages.upsert(message, MessageState::Sent);
    }
}

fn fill_recipients(channel: &mut Channel, users: &BTreeMap<UserId, User>) {
    let ids = std::mem::take(&mut channel.recipient_ids);
    if channel.recipients.is_empty() {
        channel.recipients = ids.iter().filter_map(|id| users.get(id)).cloned().collect();
    }
}

fn find_roles(members: &[Member], user: UserId) -> Option<Vec<RoleId>> {
    members
        .iter()
        .find(|member| member.id() == Some(user))
        .map(|member| member.roles.clone())
}

use crate::AppCommand;

mod calls;
pub use calls::OngoingCall;
mod arrange;
pub use arrange::ChannelMove;
mod authority;
pub use authority::{ChannelPowers, MemberPowers, ServerPowers};
mod layout;
pub use layout::RailEntry;
pub use read_state::{ALERT_ALL, ALERT_MENTIONS, ALERT_NOTHING};
mod members;
mod notes;
mod offline;
mod reconnect;
use members::GuildMember;
pub use members::MemberCounts;
pub use offline::OfflineSnapshot;
mod cooldown;
mod emoji_uses;
pub use emoji_uses::KeptEmojiUses;
mod favorites;
mod forums;
pub(crate) use forums::{FoundPosts, PostList};
mod roster;
pub use roster::BotAccess;
mod passive;
mod people;
mod presences;
mod previews;
mod profiles;
mod reactions;
mod recent;
mod roles;
mod sessions;
pub(crate) use reactions::ReactorQuery;
pub use roles::RoleMove;
mod relationships;
mod servers;
pub use servers::{Bans, Listing};
mod stickers;

mod read_state;
#[cfg(test)]
mod tests;
mod thread_roster;
mod threads;
mod unsent;
pub use unsent::{FileSource, Outgoing, OutgoingFile, Unsent, VoiceClip};
mod voice;
