use serde::Deserialize;
use serde_json::value::RawValue;

use crate::{
    CallDelete, CallUpdate, Channel, ChannelId, Entries, Guild, GuildEmoji, GuildId, GuildSettings,
    GuildSticker, Invite, LegacyUserSettings, Member, MemberListUpdate, MergedPresences, Message,
    MessageAck, MessageId, MessageUpdate, PartialPresence, PollVote, ReactionEmoji, ReadState,
    Relationship, Role, RoleId, Status, StreamEvent, ThreadMember, TimeOut, User, UserId,
    UserSettings, VoiceServer, VoiceState,
};

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Ready {
    pub user: User,
    pub session_id: String,
    #[serde(default)]
    pub resume_gateway_url: Option<String>,
    #[serde(default, deserialize_with = "crate::lenient::text_vec")]
    pub guilds: Vec<Guild>,
    #[serde(default, deserialize_with = "crate::lenient::text_vec")]
    pub private_channels: Vec<Channel>,
    #[serde(default, deserialize_with = "crate::lenient::text_vec")]
    pub users: Vec<User>,
    #[serde(default, deserialize_with = "crate::lenient::text_vec")]
    pub presences: Vec<PartialPresence>,
    #[serde(default)]
    pub merged_members: Vec<Vec<Member>>,
    #[serde(default)]
    pub merged_presences: Option<MergedPresences>,
    #[serde(default)]
    pub read_state: Entries<ReadState>,
    #[serde(default)]
    pub user_guild_settings: Entries<GuildSettings>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub sessions: Vec<SessionInfo>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub relationships: Vec<Relationship>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub user_settings_proto: Option<String>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub user_settings: Option<LegacyUserSettings>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub qos_token: Option<String>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub required_action: Option<String>,
}

impl Ready {
    pub fn session_status(&self) -> Option<Status> {
        let current = self
            .sessions
            .iter()
            .find(|session| session.session_id.as_deref() == Some(self.session_id.as_str()))?;
        match current.status {
            Status::Unknown => None,
            Status::Offline => Some(Status::Invisible),
            status @ (Status::Online | Status::Idle | Status::Dnd | Status::Invisible) => {
                Some(status)
            }
        }
    }

    pub fn settings(&self) -> Option<UserSettings> {
        self.user_settings_proto
            .as_deref()
            .and_then(UserSettings::from_proto)
            .or_else(|| self.user_settings.clone().map(UserSettings::from))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RequiredActionUpdate {
    #[serde(default)]
    pub required_action: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SettingsProtoUpdate {
    pub settings: SettingsProto,
    #[serde(default)]
    pub partial: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SettingsProto {
    #[serde(rename = "type")]
    pub kind: u8,
    pub proto: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SessionInfo {
    #[serde(default)]
    pub session_id: Option<String>,
    pub status: Status,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub client_info: Option<ClientInfo>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub activities: Option<Vec<serde_json::Value>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ClientInfo {
    pub client: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct MessageDelete {
    pub id: MessageId,
    pub channel_id: ChannelId,
    #[serde(default)]
    pub guild_id: Option<GuildId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct MessageDeleteBulk {
    pub ids: Vec<MessageId>,
    pub channel_id: ChannelId,
    #[serde(default)]
    pub guild_id: Option<GuildId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct TypingStart {
    pub channel_id: ChannelId,
    pub user_id: UserId,
    #[serde(default)]
    pub guild_id: Option<GuildId>,
    pub timestamp: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ReactionChange {
    pub channel_id: ChannelId,
    pub message_id: MessageId,
    #[serde(default)]
    pub user_id: Option<UserId>,
    #[serde(default)]
    pub member: Option<Box<Member>>,
    #[serde(default)]
    pub emoji: Option<ReactionEmoji>,
    #[serde(default, rename = "type")]
    pub kind: u8,
}

impl ReactionChange {
    pub const fn is_super(&self) -> bool {
        self.kind == 1
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ReactionAddMany {
    pub channel_id: ChannelId,
    pub message_id: MessageId,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub reactions: Vec<DebouncedReaction>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct DebouncedReaction {
    pub users: Vec<UserId>,
    pub emoji: ReactionEmoji,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PassiveUpdate {
    pub guild_id: GuildId,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub updated_channels: Vec<ChannelUnread>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub updated_voice_states: Vec<VoiceState>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub removed_voice_states: Vec<UserId>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub updated_members: Vec<Member>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct ChannelUnread {
    pub id: ChannelId,
    #[serde(default)]
    pub last_message_id: Option<MessageId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct GuildMemberUpdate {
    pub guild_id: GuildId,
    pub user: User,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub roles: Vec<RoleId>,
    #[serde(default)]
    pub nick: Option<String>,
    #[serde(default, deserialize_with = "crate::lenient::present")]
    pub communication_disabled_until: Option<TimeOut>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct GuildMemberRemove {
    pub guild_id: GuildId,
    pub user: User,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct GuildMembersChunk {
    pub guild_id: GuildId,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub members: Vec<Member>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub presences: Vec<PartialPresence>,
    #[serde(default)]
    pub chunk_index: u32,
    #[serde(default)]
    pub chunk_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct GuildRole {
    pub guild_id: GuildId,
    pub role: Role,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct GuildRoleDelete {
    pub guild_id: GuildId,
    pub role_id: RoleId,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct GuildBan {
    pub guild_id: GuildId,
    pub user: User,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct InviteDelete {
    pub code: String,
    #[serde(default)]
    pub guild_id: Option<GuildId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct GuildDelete {
    pub id: GuildId,
    #[serde(default)]
    pub unavailable: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ThreadListSync {
    pub guild_id: GuildId,
    #[serde(default)]
    pub channel_ids: Option<Vec<ChannelId>>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub threads: Vec<Channel>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub members: Option<Vec<ThreadMember>>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub most_recent_messages: Vec<Message>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ChannelPinsUpdate {
    pub channel_id: ChannelId,
    #[serde(default)]
    pub guild_id: Option<GuildId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RecipientChange {
    pub channel_id: ChannelId,
    pub user: User,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct NoteUpdate {
    pub id: UserId,
    #[serde(default)]
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct GuildEmojisUpdate {
    pub guild_id: GuildId,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub emojis: Vec<GuildEmoji>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct GuildStickersUpdate {
    pub guild_id: GuildId,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub stickers: Vec<GuildSticker>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ThreadParticipant {
    pub user_id: UserId,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub member: Option<Member>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub presence: Option<PartialPresence>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ThreadMemberListUpdate {
    pub guild_id: GuildId,
    pub thread_id: ChannelId,
    #[serde(deserialize_with = "crate::lenient::vec")]
    pub members: Vec<ThreadParticipant>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ThreadMembersUpdate {
    pub id: ChannelId,
    #[serde(default)]
    pub guild_id: Option<GuildId>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub added_members: Vec<ThreadParticipant>,
    #[serde(default)]
    pub removed_member_ids: Vec<UserId>,
}

#[derive(Clone, Debug)]
pub enum Event {
    Ready(Box<Ready>),
    Resumed,
    GuildCreate(Box<Guild>),
    GuildUpdate(Box<Guild>),
    GuildDelete { id: GuildId, unavailable: bool },
    GuildMemberAdd(Box<GuildMemberUpdate>),
    GuildMemberUpdate(Box<GuildMemberUpdate>),
    GuildMemberRemove(Box<GuildMemberRemove>),
    GuildMembersChunk(Box<GuildMembersChunk>),
    GuildRoleCreate(Box<GuildRole>),
    GuildRoleUpdate(Box<GuildRole>),
    GuildRoleDelete(GuildRoleDelete),
    GuildBanAdd(Box<GuildBan>),
    GuildBanRemove(Box<GuildBan>),
    InviteCreate(Box<Invite>),
    InviteDelete(InviteDelete),
    ChannelCreate(Box<Channel>),
    ChannelUpdate(Box<Channel>),
    ChannelDelete(Box<Channel>),
    ThreadCreate(Box<Channel>),
    ThreadUpdate(Box<Channel>),
    ThreadDelete(Box<Channel>),
    ThreadListSync(Box<ThreadListSync>),
    ThreadMemberUpdate(ThreadMember),
    ThreadMemberListUpdate(Box<ThreadMemberListUpdate>),
    ThreadMembersUpdate(Box<ThreadMembersUpdate>),
    UserSettingsProtoUpdate(Box<SettingsProtoUpdate>),
    GuildEmojisUpdate(Box<GuildEmojisUpdate>),
    GuildStickersUpdate(Box<GuildStickersUpdate>),
    RelationshipAdd(Box<Relationship>),
    RelationshipUpdate(Box<Relationship>),
    RelationshipRemove(Box<Relationship>),
    VoiceStateUpdate(Box<VoiceState>),
    VoiceServerUpdate(Box<VoiceServer>),
    CallCreate(Box<CallUpdate>),
    CallUpdate(Box<CallUpdate>),
    CallDelete(CallDelete),
    Stream(Box<StreamEvent>),
    GuildSettingsUpdate(Box<GuildSettings>),
    ChannelPinsUpdate(ChannelPinsUpdate),
    RecipientAdd(Box<RecipientChange>),
    RecipientRemove(Box<RecipientChange>),
    NoteUpdate(NoteUpdate),
    MessageCreate(Box<Message>),
    MessageUpdate(Box<MessageUpdate>),
    MessageDelete(MessageDelete),
    MessageDeleteBulk(MessageDeleteBulk),
    MessageAck(MessageAck),
    MemberListUpdate(Box<MemberListUpdate>),
    ReactionAdd(ReactionChange),
    PollVote { vote: PollVote, added: bool },
    ReactionAddMany(Box<ReactionAddMany>),
    ReactionRemove(ReactionChange),
    ReactionRemoveAll(ReactionChange),
    TypingStart(TypingStart),
    PresenceUpdate(Box<PartialPresence>),
    SessionsReplace(Vec<SessionInfo>),
    PassiveUpdate(Box<PassiveUpdate>),
    UserUpdate(Box<User>),
    RequiredAction(RequiredActionUpdate),
    Unknown { name: String, data: Box<RawValue> },
}

impl Event {
    pub fn parse(name: &str, data: &RawValue) -> serde_json::Result<Self> {
        let json = data.get();
        Ok(match name {
            "READY" => Self::Ready(serde_json::from_str(json)?),
            "RESUMED" => Self::Resumed,
            "GUILD_CREATE" => Self::GuildCreate(serde_json::from_str(json)?),
            "GUILD_UPDATE" => Self::GuildUpdate(serde_json::from_str(json)?),
            "GUILD_DELETE" => {
                let delete: GuildDelete = serde_json::from_str(json)?;
                Self::GuildDelete {
                    id: delete.id,
                    unavailable: delete.unavailable,
                }
            }
            "GUILD_MEMBER_ADD" => Self::GuildMemberAdd(serde_json::from_str(json)?),
            "GUILD_MEMBER_UPDATE" => Self::GuildMemberUpdate(serde_json::from_str(json)?),
            "GUILD_MEMBER_REMOVE" => Self::GuildMemberRemove(serde_json::from_str(json)?),
            "GUILD_MEMBERS_CHUNK" => Self::GuildMembersChunk(serde_json::from_str(json)?),
            "GUILD_ROLE_CREATE" => Self::GuildRoleCreate(serde_json::from_str(json)?),
            "GUILD_ROLE_UPDATE" => Self::GuildRoleUpdate(serde_json::from_str(json)?),
            "GUILD_ROLE_DELETE" => Self::GuildRoleDelete(serde_json::from_str(json)?),
            "GUILD_BAN_ADD" => Self::GuildBanAdd(serde_json::from_str(json)?),
            "GUILD_BAN_REMOVE" => Self::GuildBanRemove(serde_json::from_str(json)?),
            "INVITE_CREATE" => Self::InviteCreate(serde_json::from_str(json)?),
            "INVITE_DELETE" => Self::InviteDelete(serde_json::from_str(json)?),
            "CHANNEL_CREATE" => Self::ChannelCreate(serde_json::from_str(json)?),
            "CHANNEL_UPDATE" => Self::ChannelUpdate(serde_json::from_str(json)?),
            "CHANNEL_DELETE" => Self::ChannelDelete(serde_json::from_str(json)?),
            "THREAD_CREATE" => Self::ThreadCreate(serde_json::from_str(json)?),
            "THREAD_UPDATE" => Self::ThreadUpdate(serde_json::from_str(json)?),
            "THREAD_DELETE" => Self::ThreadDelete(serde_json::from_str(json)?),
            "THREAD_LIST_SYNC" => Self::ThreadListSync(serde_json::from_str(json)?),
            "THREAD_MEMBER_UPDATE" => Self::ThreadMemberUpdate(serde_json::from_str(json)?),
            "THREAD_MEMBER_LIST_UPDATE" => {
                Self::ThreadMemberListUpdate(serde_json::from_str(json)?)
            }
            "THREAD_MEMBERS_UPDATE" => Self::ThreadMembersUpdate(serde_json::from_str(json)?),
            "GUILD_EMOJIS_UPDATE" => Self::GuildEmojisUpdate(serde_json::from_str(json)?),
            "GUILD_STICKERS_UPDATE" => Self::GuildStickersUpdate(serde_json::from_str(json)?),
            "RELATIONSHIP_ADD" => Self::RelationshipAdd(serde_json::from_str(json)?),
            "RELATIONSHIP_UPDATE" => Self::RelationshipUpdate(serde_json::from_str(json)?),
            "RELATIONSHIP_REMOVE" => Self::RelationshipRemove(serde_json::from_str(json)?),
            "VOICE_STATE_UPDATE" => Self::VoiceStateUpdate(serde_json::from_str(json)?),
            "VOICE_SERVER_UPDATE" => Self::VoiceServerUpdate(serde_json::from_str(json)?),
            "CALL_CREATE" => Self::CallCreate(serde_json::from_str(json)?),
            "CALL_UPDATE" => Self::CallUpdate(serde_json::from_str(json)?),
            "CALL_DELETE" => Self::CallDelete(serde_json::from_str(json)?),
            "STREAM_CREATE" => Self::stream(StreamEvent::Create(serde_json::from_str(json)?)),
            "STREAM_SERVER_UPDATE" => {
                Self::stream(StreamEvent::Server(serde_json::from_str(json)?))
            }
            "STREAM_UPDATE" => Self::stream(StreamEvent::Update(serde_json::from_str(json)?)),
            "STREAM_DELETE" => Self::stream(StreamEvent::Delete(serde_json::from_str(json)?)),
            "USER_GUILD_SETTINGS_UPDATE" => Self::GuildSettingsUpdate(serde_json::from_str(json)?),
            "CHANNEL_RECIPIENT_ADD" => Self::RecipientAdd(serde_json::from_str(json)?),
            "CHANNEL_RECIPIENT_REMOVE" => Self::RecipientRemove(serde_json::from_str(json)?),
            "USER_NOTE_UPDATE" => Self::NoteUpdate(serde_json::from_str(json)?),
            "CHANNEL_PINS_UPDATE" => Self::ChannelPinsUpdate(serde_json::from_str(json)?),
            "USER_SETTINGS_PROTO_UPDATE" => {
                Self::UserSettingsProtoUpdate(serde_json::from_str(json)?)
            }
            "MESSAGE_CREATE" => Self::MessageCreate(serde_json::from_str(json)?),
            "MESSAGE_UPDATE" => Self::MessageUpdate(serde_json::from_str(json)?),
            "MESSAGE_DELETE" => Self::MessageDelete(serde_json::from_str(json)?),
            "MESSAGE_DELETE_BULK" => Self::MessageDeleteBulk(serde_json::from_str(json)?),
            "MESSAGE_POLL_VOTE_ADD" => Self::PollVote {
                vote: serde_json::from_str(json)?,
                added: true,
            },
            "MESSAGE_POLL_VOTE_REMOVE" => Self::PollVote {
                vote: serde_json::from_str(json)?,
                added: false,
            },
            "MESSAGE_REACTION_ADD" => Self::ReactionAdd(serde_json::from_str(json)?),
            "MESSAGE_REACTION_ADD_MANY" => Self::ReactionAddMany(serde_json::from_str(json)?),
            "MESSAGE_REACTION_REMOVE" => Self::ReactionRemove(serde_json::from_str(json)?),
            "MESSAGE_REACTION_REMOVE_ALL" | "MESSAGE_REACTION_REMOVE_EMOJI" => {
                Self::ReactionRemoveAll(serde_json::from_str(json)?)
            }
            "GUILD_MEMBER_LIST_UPDATE" => Self::MemberListUpdate(serde_json::from_str(json)?),
            "MESSAGE_ACK" => Self::MessageAck(serde_json::from_str(json)?),
            "TYPING_START" => Self::TypingStart(serde_json::from_str(json)?),
            "PRESENCE_UPDATE" => Self::PresenceUpdate(serde_json::from_str(json)?),
            "SESSIONS_REPLACE" => Self::SessionsReplace(serde_json::from_str(json)?),
            "USER_UPDATE" => Self::UserUpdate(serde_json::from_str(json)?),
            "USER_REQUIRED_ACTION_UPDATE" => Self::RequiredAction(serde_json::from_str(json)?),
            "PASSIVE_UPDATE_V2" => Self::PassiveUpdate(serde_json::from_str(json)?),
            other => Self::unknown(other, data),
        })
    }

    fn stream(event: StreamEvent) -> Self {
        Self::Stream(Box::new(event))
    }

    pub fn unknown(name: &str, data: &RawValue) -> Self {
        Self::Unknown {
            name: name.to_owned(),
            data: data.to_owned(),
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Ready(_) => "READY",
            Self::Resumed => "RESUMED",
            Self::GuildCreate(_) => "GUILD_CREATE",
            Self::GuildUpdate(_) => "GUILD_UPDATE",
            Self::GuildDelete { .. } => "GUILD_DELETE",
            Self::GuildMemberAdd(_) => "GUILD_MEMBER_ADD",
            Self::GuildMemberUpdate(_) => "GUILD_MEMBER_UPDATE",
            Self::GuildMemberRemove(_) => "GUILD_MEMBER_REMOVE",
            Self::GuildMembersChunk(_) => "GUILD_MEMBERS_CHUNK",
            Self::GuildRoleCreate(_) => "GUILD_ROLE_CREATE",
            Self::GuildRoleUpdate(_) => "GUILD_ROLE_UPDATE",
            Self::GuildRoleDelete(_) => "GUILD_ROLE_DELETE",
            Self::GuildBanAdd(_) => "GUILD_BAN_ADD",
            Self::GuildBanRemove(_) => "GUILD_BAN_REMOVE",
            Self::InviteCreate(_) => "INVITE_CREATE",
            Self::InviteDelete(_) => "INVITE_DELETE",
            Self::ChannelCreate(_) => "CHANNEL_CREATE",
            Self::ChannelUpdate(_) => "CHANNEL_UPDATE",
            Self::ChannelDelete(_) => "CHANNEL_DELETE",
            Self::ThreadCreate(_) => "THREAD_CREATE",
            Self::ThreadUpdate(_) => "THREAD_UPDATE",
            Self::ThreadDelete(_) => "THREAD_DELETE",
            Self::ThreadListSync(_) => "THREAD_LIST_SYNC",
            Self::ThreadMemberUpdate(_) => "THREAD_MEMBER_UPDATE",
            Self::ThreadMemberListUpdate(_) => "THREAD_MEMBER_LIST_UPDATE",
            Self::ThreadMembersUpdate(_) => "THREAD_MEMBERS_UPDATE",
            Self::UserSettingsProtoUpdate(_) => "USER_SETTINGS_PROTO_UPDATE",
            Self::GuildEmojisUpdate(_) => "GUILD_EMOJIS_UPDATE",
            Self::GuildStickersUpdate(_) => "GUILD_STICKERS_UPDATE",
            Self::RelationshipAdd(_) => "RELATIONSHIP_ADD",
            Self::RelationshipUpdate(_) => "RELATIONSHIP_UPDATE",
            Self::RelationshipRemove(_) => "RELATIONSHIP_REMOVE",
            Self::VoiceStateUpdate(_) => "VOICE_STATE_UPDATE",
            Self::VoiceServerUpdate(_) => "VOICE_SERVER_UPDATE",
            Self::CallCreate(_) => "CALL_CREATE",
            Self::CallUpdate(_) => "CALL_UPDATE",
            Self::CallDelete(_) => "CALL_DELETE",
            Self::Stream(event) => event.name(),
            Self::GuildSettingsUpdate(_) => "USER_GUILD_SETTINGS_UPDATE",
            Self::RecipientAdd(_) => "CHANNEL_RECIPIENT_ADD",
            Self::RecipientRemove(_) => "CHANNEL_RECIPIENT_REMOVE",
            Self::NoteUpdate(_) => "USER_NOTE_UPDATE",
            Self::ChannelPinsUpdate(_) => "CHANNEL_PINS_UPDATE",

            Self::MessageCreate(_) => "MESSAGE_CREATE",
            Self::MessageUpdate(_) => "MESSAGE_UPDATE",
            Self::MessageDelete(_) => "MESSAGE_DELETE",
            Self::MessageDeleteBulk(_) => "MESSAGE_DELETE_BULK",
            Self::MessageAck(_) => "MESSAGE_ACK",
            Self::MemberListUpdate(_) => "GUILD_MEMBER_LIST_UPDATE",
            Self::PollVote { added: true, .. } => "MESSAGE_POLL_VOTE_ADD",
            Self::PollVote { added: false, .. } => "MESSAGE_POLL_VOTE_REMOVE",
            Self::ReactionAdd(_) => "MESSAGE_REACTION_ADD",
            Self::ReactionAddMany(_) => "MESSAGE_REACTION_ADD_MANY",
            Self::ReactionRemove(_) => "MESSAGE_REACTION_REMOVE",
            Self::ReactionRemoveAll(_) => "MESSAGE_REACTION_REMOVE_ALL",
            Self::TypingStart(_) => "TYPING_START",
            Self::PresenceUpdate(_) => "PRESENCE_UPDATE",
            Self::SessionsReplace(_) => "SESSIONS_REPLACE",
            Self::UserUpdate(_) => "USER_UPDATE",
            Self::RequiredAction(_) => "USER_REQUIRED_ACTION_UPDATE",
            Self::PassiveUpdate(_) => "PASSIVE_UPDATE_V2",
            Self::Unknown { name, .. } => name,
        }
    }
}
