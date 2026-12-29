use std::fmt::Write as _;

use discidium_model::{Application, ChannelId, GuildId, Id, MessageId};
use serde::{Deserialize, Serialize};

use crate::CheckMethod;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Method {
    Get,
    Post,
    Patch,
    Put,
    Delete,
}

impl Method {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Patch => "PATCH",
            Self::Put => "PUT",
            Self::Delete => "DELETE",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CommandScope {
    Guild(GuildId),
    Channel(ChannelId),
    User,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Caller {
    User,
    Bot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageReference {
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guild_id: Option<GuildId>,
    pub message_id: MessageId,
    pub channel_id: ChannelId,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UploadedFile {
    pub id: String,
    pub filename: String,
    pub uploaded_filename: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waveform: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CreateMessage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mobile_network_type: Option<String>,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonce: Option<String>,
    #[serde(default)]
    pub tts: bool,
    #[serde(default)]
    pub flags: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_reference: Option<MessageReference>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_mentions: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<UploadedFile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sticker_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poll: Option<Box<serde_json::Value>>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Upload {
    pub name: String,
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for Upload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Upload")
            .field("name", &self.name)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct NewPost {
    pub title: String,
    pub tags: Vec<discidium_model::Id<discidium_model::ForumTag>>,
    pub message: CreateMessage,
}

impl NewPost {
    fn body(&self) -> serde_json::Value {
        serde_json::json!({
            "name": self.title,
            "auto_archive_duration": POST_ARCHIVE_MINUTES,
            "applied_tags": self.tags,
            "message": self.message,
        })
    }
}

const POST_ARCHIVE_MINUTES: u32 = 4320;
const GIF_FORMAT: &str = "webm";

#[derive(Clone, Debug, PartialEq)]
pub enum Endpoint {
    CurrentUser,
    GetMessages {
        channel: ChannelId,
        before: Option<MessageId>,
        limit: u8,
    },
    GetMessagesAround {
        channel: ChannelId,
        around: MessageId,
        limit: u8,
    },
    CreateMessage {
        channel: ChannelId,
        message: CreateMessage,
    },
    TriggerTyping {
        channel: ChannelId,
    },
    UploadMessage {
        channel: ChannelId,
        message: Box<CreateMessage>,
        files: Vec<Upload>,
    },
    CreateAttachment {
        channel: ChannelId,
        id: usize,
        filename: String,
        size: usize,
    },
    AckMessage {
        channel: ChannelId,
        message: MessageId,
        token: Option<serde_json::Value>,
        last_viewed: u64,
        flags: Option<u8>,
    },
    EditMessage {
        channel: ChannelId,
        message: MessageId,
        content: String,
    },
    DeleteMessage {
        channel: ChannelId,
        message: MessageId,
    },
    OpenDm {
        recipients: Vec<discidium_model::UserId>,
    },
    GetReactors {
        channel: ChannelId,
        message: MessageId,
        emoji: String,
        burst: bool,
    },
    AddReaction {
        channel: ChannelId,
        message: MessageId,
        emoji: String,
    },
    RemoveReaction {
        channel: ChannelId,
        message: MessageId,
        emoji: String,
    },
    GetGuildChannels {
        guild: GuildId,
    },
    AcceptFriend {
        user: discidium_model::UserId,
    },
    JoinThread {
        thread: ChannelId,
    },
    StartThread {
        channel: ChannelId,
        message: MessageId,
        announcement: bool,
        name: String,
    },
    GetPins {
        channel: ChannelId,
    },
    PinMessage {
        channel: ChannelId,
        message: MessageId,
    },
    UnpinMessage {
        channel: ChannelId,
        message: MessageId,
    },
    ExpirePoll {
        channel: ChannelId,
        message: MessageId,
    },
    VotePoll {
        channel: ChannelId,
        message: MessageId,
        answers: Vec<u32>,
    },
    Interact {
        interaction: serde_json::Value,
    },
    ForumPosts {
        channel: ChannelId,
    },
    ActiveThreads {
        guild: GuildId,
    },
    MarkUnread {
        channel: ChannelId,
        message: MessageId,
    },
    LeaveGuild {
        guild: GuildId,
    },
    CloseDm {
        channel: ChannelId,
    },
    GetCall {
        channel: ChannelId,
    },
    RingCall {
        channel: ChannelId,
        recipients: Option<Vec<discidium_model::UserId>>,
    },
    StopRinging {
        channel: ChannelId,
        recipients: Option<Vec<discidium_model::UserId>>,
    },
    GetCommands {
        scope: CommandScope,
    },
    StickerPacks {
        locale: &'static str,
    },
    GifCategories {
        locale: &'static str,
    },
    TrendingGifs {
        locale: &'static str,
    },
    SearchGifs {
        query: String,
        locale: &'static str,
    },
    SelectGif {
        id: String,
        query: String,
    },
    EditGroup {
        group: ChannelId,
        changes: serde_json::Value,
    },
    AddToGroup {
        group: ChannelId,
        user: discidium_model::UserId,
    },
    RemoveFromGroup {
        group: ChannelId,
        user: discidium_model::UserId,
    },
    GetNote {
        user: discidium_model::UserId,
    },
    SetNote {
        user: discidium_model::UserId,
        note: String,
    },
    EditAccount {
        guild: Option<GuildId>,
        changes: serde_json::Value,
    },
    EditProfile {
        guild: Option<GuildId>,
        changes: serde_json::Value,
    },
    GetMentions,
    GetProfile {
        user: discidium_model::UserId,
        guild: Option<GuildId>,
    },
    GetUser {
        user: discidium_model::UserId,
    },
    GetInvite {
        code: String,
    },
    JoinInvite {
        code: String,
        session: Option<String>,
        context: serde_json::Value,
    },
    CurrentApplication,
    GetApplicationRpc {
        application: Id<Application>,
    },
    GetChannel {
        channel: ChannelId,
    },
    GetSettingsProto {
        kind: u8,
    },
    UpdateSettingsProto {
        kind: u8,
        settings: String,
        based_on: Option<u32>,
    },
    SearchGuild {
        guild: GuildId,
        content: String,
    },
    SearchChannel {
        channel: ChannelId,
        content: String,
    },
    AckBulk {
        read_states: Vec<(ChannelId, MessageId)>,
    },
    UpdateGuildSettings {
        guild: GuildId,
        settings: serde_json::Value,
    },
    BlockUser {
        user: discidium_model::UserId,
    },
    RequestFriend {
        username: String,
    },
    RemoveRelationship {
        user: discidium_model::UserId,
    },
    Server {
        request: ServerRequest,
        reason: Option<String>,
    },
    CreatePost {
        channel: ChannelId,
        post: Box<NewPost>,
        files: Vec<Upload>,
    },
    FinishCheck {
        ticket: String,
        method: CheckMethod,
        code: String,
    },
    TextCheckCode {
        ticket: String,
    },
    Raw {
        method: Method,
        path: String,
        body: Option<serde_json::Value>,
    },
}

pub struct Written<'a> {
    pub channel: ChannelId,
    pub text: &'a mut String,
    pub edit: bool,
}

impl Endpoint {
    pub fn written(&mut self) -> Option<Written<'_>> {
        let (channel, text, edit) = if let Self::CreateMessage { channel, message } = self {
            (*channel, &mut message.content, false)
        } else if let Self::UploadMessage {
            channel, message, ..
        } = self
        {
            (*channel, &mut message.content, false)
        } else if let Self::CreatePost { channel, post, .. } = self {
            (*channel, &mut post.message.content, false)
        } else if let Self::EditMessage {
            channel, content, ..
        } = self
        {
            (*channel, content, true)
        } else {
            return None;
        };
        (!text.is_empty()).then_some(Written {
            channel,
            text,
            edit,
        })
    }

    pub const fn method(&self, caller: Caller) -> Method {
        match self {
            Self::CurrentUser
            | Self::CurrentApplication
            | Self::GetApplicationRpc { .. }
            | Self::GetChannel { .. }
            | Self::GetCall { .. }
            | Self::GetSettingsProto { .. }
            | Self::GetMessages { .. }
            | Self::GetGuildChannels { .. }
            | Self::GetInvite { .. }
            | Self::GetProfile { .. }
            | Self::GetUser { .. }
            | Self::GetNote { .. }
            | Self::StickerPacks { .. }
            | Self::GifCategories { .. }
            | Self::TrendingGifs { .. }
            | Self::SearchGifs { .. }
            | Self::GetMentions
            | Self::GetCommands { .. }
            | Self::GetPins { .. }
            | Self::GetMessagesAround { .. }
            | Self::ForumPosts { .. }
            | Self::ActiveThreads { .. }
            | Self::GetReactors { .. }
            | Self::SearchGuild { .. }
            | Self::SearchChannel { .. } => Method::Get,
            Self::SelectGif { .. }
            | Self::RingCall { .. }
            | Self::StopRinging { .. }
            | Self::RequestFriend { .. }
            | Self::Interact { .. }
            | Self::CreateMessage { .. }
            | Self::CreateAttachment { .. }
            | Self::UploadMessage { .. }
            | Self::TriggerTyping { .. }
            | Self::AckMessage { .. }
            | Self::MarkUnread { .. }
            | Self::JoinInvite { .. }
            | Self::StartThread { .. }
            | Self::AckBulk { .. }
            | Self::ExpirePoll { .. }
            | Self::FinishCheck { .. }
            | Self::CreatePost { .. }
            | Self::TextCheckCode { .. } => Method::Post,
            Self::EditMessage { .. }
            | Self::EditGroup { .. }
            | Self::EditAccount { .. }
            | Self::EditProfile { .. }
            | Self::UpdateGuildSettings { .. }
            | Self::UpdateSettingsProto { .. } => Method::Patch,
            Self::AddReaction { .. }
            | Self::AddToGroup { .. }
            | Self::SetNote { .. }
            | Self::AcceptFriend { .. }
            | Self::BlockUser { .. }
            | Self::VotePoll { .. }
            | Self::PinMessage { .. } => Method::Put,
            Self::JoinThread { .. } => match caller {
                Caller::User => Method::Post,
                Caller::Bot => Method::Put,
            },
            Self::OpenDm { .. } => Method::Post,
            Self::DeleteMessage { .. }
            | Self::RemoveFromGroup { .. }
            | Self::UnpinMessage { .. }
            | Self::RemoveReaction { .. }
            | Self::RemoveRelationship { .. }
            | Self::CloseDm { .. }
            | Self::LeaveGuild { .. } => Method::Delete,
            Self::Server { request, .. } => request.method(),
            Self::Raw { method, .. } => *method,
        }
    }

    pub fn path(&self, caller: Caller) -> String {
        match self {
            Self::CurrentUser => "/users/@me".to_owned(),
            Self::CurrentApplication => "/applications/@me".to_owned(),
            Self::GetApplicationRpc { application } => format!("/applications/{application}/rpc"),
            Self::GetChannel { channel } => format!("/channels/{channel}"),
            Self::GetMessages {
                channel,
                before,
                limit,
            } => {
                let mut path = format!("/channels/{channel}/messages?");
                if let Some(before) = before {
                    let _ = write!(path, "before={before}&");
                }
                let _ = write!(path, "limit={limit}");
                path
            }
            Self::CreateMessage { channel, .. } | Self::UploadMessage { channel, .. } => {
                format!("/channels/{channel}/messages")
            }
            Self::CreateAttachment { channel, .. } => format!("/channels/{channel}/attachments"),
            Self::TriggerTyping { channel } => format!("/channels/{channel}/typing"),
            Self::OpenDm { .. } => "/users/@me/channels".to_owned(),
            Self::AckMessage {
                channel, message, ..
            }
            | Self::MarkUnread { channel, message } => {
                format!("/channels/{channel}/messages/{message}/ack")
            }
            Self::GetCall { channel } => format!("/channels/{channel}/call"),
            Self::RingCall { channel, .. } => format!("/channels/{channel}/call/ring"),
            Self::StopRinging { channel, .. } => {
                format!("/channels/{channel}/call/stop-ringing")
            }
            Self::CloseDm { channel } => format!("/channels/{channel}?silent=false"),
            Self::LeaveGuild { guild } => format!("/users/@me/guilds/{guild}"),
            Self::GetCommands { scope } => match scope {
                CommandScope::Guild(guild) => format!("/guilds/{guild}/application-command-index"),
                CommandScope::Channel(channel) => {
                    format!("/channels/{channel}/application-command-index")
                }
                CommandScope::User => "/users/@me/application-command-index".to_owned(),
            },
            Self::StickerPacks { locale } => format!("/sticker-packs?locale={locale}"),
            Self::GifCategories { locale } => {
                format!("/gifs/trending?locale={locale}&media_format={GIF_FORMAT}")
            }
            Self::TrendingGifs { locale } => {
                format!("/gifs/trending-gifs?media_format={GIF_FORMAT}&locale={locale}")
            }
            Self::SearchGifs { query, locale } => format!(
                "/gifs/search?q={}&media_format={GIF_FORMAT}&locale={locale}",
                percent_encode(query)
            ),
            Self::SelectGif { .. } => "/gifs/select".to_owned(),
            Self::EditGroup { group, .. } => format!("/channels/{group}"),
            Self::AddToGroup { group, user } | Self::RemoveFromGroup { group, user } => {
                format!("/channels/{group}/recipients/{user}")
            }
            Self::GetNote { user } | Self::SetNote { user, .. } => {
                format!("/users/@me/notes/{user}")
            }
            Self::EditAccount { guild, .. } => match guild {
                Some(guild) => format!("/guilds/{guild}/members/@me"),
                None => "/users/@me".to_owned(),
            },
            Self::EditProfile { guild, .. } => match guild {
                Some(guild) => format!("/guilds/{guild}/profile/@me"),
                None => "/users/@me/profile".to_owned(),
            },
            Self::GetMentions => "/users/@me/mentions?limit=25&roles=true&everyone=true".to_owned(),
            Self::GetProfile { user, guild } => {
                let mut path = format!(
                    "/users/{user}/profile?type=popout&with_mutual_guilds=true&with_mutual_friends=true&with_mutual_friends_count=false"
                );
                if let Some(guild) = guild {
                    let _ = write!(path, "&guild_id={guild}");
                }
                path
            }
            Self::GetUser { user } => format!("/users/{user}"),
            Self::GetInvite { code } => format!(
                "/invites/{0}?inputValue={0}&with_counts=true&with_expiration=true&with_permissions=true",
                percent_encode(code)
            ),
            Self::JoinInvite { code, .. } => format!("/invites/{}", percent_encode(code)),
            Self::GetSettingsProto { kind } | Self::UpdateSettingsProto { kind, .. } => {
                format!("/users/@me/settings-proto/{kind}")
            }
            Self::EditMessage {
                channel, message, ..
            }
            | Self::DeleteMessage { channel, message } => {
                format!("/channels/{channel}/messages/{message}")
            }
            Self::GetReactors {
                channel,
                message,
                emoji,
                burst,
            } => format!(
                "/channels/{channel}/messages/{message}/reactions/{}?limit=100&type={}",
                percent_encode(emoji),
                u8::from(*burst)
            ),
            Self::AddReaction {
                channel,
                message,
                emoji,
            } => {
                let query = match caller {
                    Caller::User => "?location=Message&type=0",
                    Caller::Bot => "",
                };
                format!(
                    "/channels/{channel}/messages/{message}/reactions/{}/@me{query}",
                    percent_encode(emoji)
                )
            }
            Self::RemoveReaction {
                channel,
                message,
                emoji,
            } => {
                let target = match caller {
                    Caller::User => "0/@me?location=Message&burst=false",
                    Caller::Bot => "@me",
                };
                format!(
                    "/channels/{channel}/messages/{message}/reactions/{}/{target}",
                    percent_encode(emoji)
                )
            }
            Self::GetGuildChannels { guild } => format!("/guilds/{guild}/channels"),
            Self::AcceptFriend { user }
            | Self::BlockUser { user }
            | Self::RemoveRelationship { user } => {
                format!("/users/@me/relationships/{user}")
            }
            Self::RequestFriend { .. } => "/users/@me/relationships".to_owned(),
            Self::AckBulk { .. } => "/read-states/ack-bulk".to_owned(),
            Self::GetPins { channel } => format!("/channels/{channel}/messages/pins?limit=50"),
            Self::ExpirePoll { channel, message } => {
                format!("/channels/{channel}/polls/{message}/expire")
            }
            Self::VotePoll {
                channel, message, ..
            } => format!("/channels/{channel}/polls/{message}/answers/@me"),
            Self::Interact { .. } => "/interactions".to_owned(),
            Self::PinMessage { channel, message } | Self::UnpinMessage { channel, message } => {
                format!("/channels/{channel}/messages/pins/{message}")
            }
            Self::JoinThread { thread } => {
                let query = match caller {
                    Caller::User => "?location=Banner",
                    Caller::Bot => "",
                };
                format!("/channels/{thread}/thread-members/@me{query}")
            }
            Self::StartThread {
                channel, message, ..
            } => format!("/channels/{channel}/messages/{message}/threads"),
            Self::ForumPosts { channel } => format!(
                "/channels/{channel}/threads/search?archived=false&sort_by=last_message_time&sort_order=desc&limit=25&offset=0"
            ),
            Self::ActiveThreads { guild } => format!("/guilds/{guild}/threads/active"),
            Self::GetMessagesAround {
                channel,
                around,
                limit,
            } => format!("/channels/{channel}/messages?limit={limit}&around={around}"),
            Self::SearchGuild { guild, content } => format!(
                "/guilds/{guild}/messages/search?content={}",
                percent_encode(content)
            ),
            Self::SearchChannel { channel, content } => format!(
                "/channels/{channel}/messages/search?content={}",
                percent_encode(content)
            ),
            Self::UpdateGuildSettings { .. } => "/users/@me/guilds/settings".to_owned(),
            Self::Server { request, .. } => request.path(),
            Self::FinishCheck { .. } => "/mfa/finish".to_owned(),
            Self::CreatePost { channel, .. } => {
                format!("/channels/{channel}/threads?use_nested_fields=true")
            }
            Self::TextCheckCode { .. } => "/auth/mfa/sms/send".to_owned(),
            Self::Raw { path, .. } => path.clone(),
        }
    }

    pub fn body(&self, caller: Caller) -> serde_json::Result<Option<String>> {
        match self {
            Self::CreateMessage { message, .. } => serde_json::to_string(message).map(Some),
            Self::VotePoll { answers, .. } => {
                serde_json::to_string(&serde_json::json!({ "answer_ids": answers })).map(Some)
            }
            Self::Interact { interaction } => serde_json::to_string(interaction).map(Some),
            Self::SetNote { note, .. } => {
                serde_json::to_string(&serde_json::json!({ "note": note })).map(Some)
            }
            Self::EditGroup { changes, .. }
            | Self::EditAccount { changes, .. }
            | Self::EditProfile { changes, .. } => serde_json::to_string(changes).map(Some),
            Self::CreateAttachment {
                id, filename, size, ..
            } => {
                let file = serde_json::json!({
                    "filename": filename,
                    "file_size": size,
                    "id": id.to_string(),
                    "is_clip": false,
                    "original_content_type":
                        mime_guess::from_path(filename).first_raw().unwrap_or_default(),
                });
                serde_json::to_string(&serde_json::json!({ "files": [file] })).map(Some)
            }
            Self::AckMessage {
                token,
                last_viewed,
                flags,
                ..
            } => {
                let mut body = serde_json::json!({ "token": token, "last_viewed": last_viewed });
                if let (Some(flags), Some(body)) = (flags, body.as_object_mut()) {
                    body.insert("flags".to_owned(), (*flags).into());
                }
                serde_json::to_string(&body).map(Some)
            }
            Self::MarkUnread { .. } => Ok(Some(r#"{"manual":true,"mention_count":0}"#.to_owned())),
            Self::LeaveGuild { .. } => Ok(Some(r#"{"lurking":false}"#.to_owned())),
            Self::JoinInvite { session, .. } => {
                serde_json::to_string(&serde_json::json!({ "session_id": session })).map(Some)
            }
            Self::AddToGroup { .. }
            | Self::RemoveFromGroup { .. }
            | Self::GetNote { .. }
            | Self::JoinThread { .. }
            | Self::CloseDm { .. }
            | Self::GetCall { .. } => Ok(None),
            Self::RingCall { recipients, .. } => {
                serde_json::to_string(&serde_json::json!({ "recipients": recipients })).map(Some)
            }
            Self::StopRinging { recipients, .. } => match recipients {
                Some(recipients) => {
                    serde_json::to_string(&serde_json::json!({ "recipients": recipients }))
                        .map(Some)
                }
                None => Ok(Some("{}".to_owned())),
            },
            Self::StartThread {
                name, announcement, ..
            } => {
                let mut body = serde_json::json!({ "name": name, "auto_archive_duration": 1440 });
                if caller == Caller::User
                    && let Some(body) = body.as_object_mut()
                {
                    let kind = if *announcement { 10 } else { 11 };
                    body.insert("type".to_owned(), kind.into());
                    body.insert("location".to_owned(), "Message".into());
                }
                serde_json::to_string(&body).map(Some)
            }

            Self::SelectGif { id, query } => {
                serde_json::to_string(&serde_json::json!({ "id": id, "q": query })).map(Some)
            }
            Self::UpdateSettingsProto {
                settings, based_on, ..
            } => {
                let mut body = serde_json::json!({ "settings": settings });
                if let (Some(version), Some(body)) = (based_on, body.as_object_mut()) {
                    body.insert("required_data_version".to_owned(), (*version).into());
                }
                serde_json::to_string(&body).map(Some)
            }

            Self::AcceptFriend { .. } => {
                Ok(Some(r#"{"confirm_stranger_request":false}"#.to_owned()))
            }
            Self::BlockUser { .. } => Ok(Some(r#"{"type":2}"#.to_owned())),
            Self::RequestFriend { username } => serde_json::to_string(
                &serde_json::json!({ "username": username, "discriminator": null }),
            )
            .map(Some),
            Self::AckBulk { read_states } => {
                let read_states: Vec<serde_json::Value> = read_states
                    .iter()
                    .map(|(channel, message)| {
                        serde_json::json!({
                            "channel_id": channel,
                            "message_id": message,
                            "read_state_type": 0,
                        })
                    })
                    .collect();
                serde_json::to_string(&serde_json::json!({ "read_states": read_states })).map(Some)
            }
            Self::UpdateGuildSettings { guild, settings } => {
                let guilds = serde_json::json!({ guild.to_string(): settings });
                serde_json::to_string(&serde_json::json!({ "guilds": guilds })).map(Some)
            }

            Self::OpenDm { recipients } => {
                let body = match caller {
                    Caller::Bot => serde_json::json!({ "recipient_id": recipients.first() }),
                    Caller::User => serde_json::json!({ "recipients": recipients }),
                };
                serde_json::to_string(&body).map(Some)
            }
            Self::EditMessage { content, .. } => {
                serde_json::to_string(&serde_json::json!({ "content": content })).map(Some)
            }
            Self::Server { request, .. } => request
                .body()
                .map(|body| serde_json::to_string(&body))
                .transpose(),
            Self::CreatePost { files, .. } if !files.is_empty() => Ok(None),
            Self::CreatePost { post, .. } => serde_json::to_string(&post.body()).map(Some),
            Self::FinishCheck {
                ticket,
                method,
                code,
            } => serde_json::to_string(&serde_json::json!({
                "ticket": ticket,
                "mfa_type": method.name(),
                "data": code,
            }))
            .map(Some),
            Self::TextCheckCode { ticket } => {
                serde_json::to_string(&serde_json::json!({ "ticket": ticket })).map(Some)
            }
            Self::Raw {
                body: Some(body), ..
            } => serde_json::to_string(body).map(Some),
            Self::CurrentUser
            | Self::CurrentApplication
            | Self::GetApplicationRpc { .. }
            | Self::GetChannel { .. }
            | Self::GetSettingsProto { .. }
            | Self::GetMessages { .. }
            | Self::TriggerTyping { .. }
            | Self::DeleteMessage { .. }
            | Self::UploadMessage { .. }
            | Self::GetReactors { .. }
            | Self::AddReaction { .. }
            | Self::RemoveReaction { .. }
            | Self::GetGuildChannels { .. }
            | Self::RemoveRelationship { .. }
            | Self::PinMessage { .. }
            | Self::UnpinMessage { .. }
            | Self::GetInvite { .. }
            | Self::GetProfile { .. }
            | Self::GetUser { .. }
            | Self::ExpirePoll { .. }
            | Self::StickerPacks { .. }
            | Self::GifCategories { .. }
            | Self::TrendingGifs { .. }
            | Self::SearchGifs { .. }
            | Self::GetMentions
            | Self::GetCommands { .. }
            | Self::GetPins { .. }
            | Self::GetMessagesAround { .. }
            | Self::ForumPosts { .. }
            | Self::ActiveThreads { .. }
            | Self::SearchGuild { .. }
            | Self::SearchChannel { .. }
            | Self::Raw { body: None, .. } => Ok(None),
        }
    }

    pub fn context(&self) -> Option<serde_json::Value> {
        match self {
            Self::JoinInvite { context, .. } => Some(context.clone()),
            Self::Server { request, .. } => request.context(),
            Self::AcceptFriend { .. }
            | Self::BlockUser { .. }
            | Self::RemoveRelationship { .. } => Some(serde_json::json!({ "location": "Friends" })),
            Self::RequestFriend { .. } => Some(serde_json::json!({ "location": "Add Friend" })),
            Self::OpenDm { recipients } if recipients.len() > 1 => {
                Some(serde_json::json!({ "location": "New Group DM" }))
            }
            Self::OpenDm { .. } => Some(serde_json::json!({})),
            Self::CurrentUser
            | Self::CurrentApplication
            | Self::GetApplicationRpc { .. }
            | Self::GetChannel { .. }
            | Self::GetSettingsProto { .. }
            | Self::GetMessages { .. }
            | Self::GetMessagesAround { .. }
            | Self::CreateMessage { .. }
            | Self::CreateAttachment { .. }
            | Self::TriggerTyping { .. }
            | Self::UploadMessage { .. }
            | Self::AckMessage { .. }
            | Self::EditGroup { .. }
            | Self::AddToGroup { .. }
            | Self::RemoveFromGroup { .. }
            | Self::GetNote { .. }
            | Self::SetNote { .. }
            | Self::EditAccount { .. }
            | Self::EditProfile { .. }
            | Self::EditMessage { .. }
            | Self::DeleteMessage { .. }
            | Self::GetReactors { .. }
            | Self::AddReaction { .. }
            | Self::RemoveReaction { .. }
            | Self::GetGuildChannels { .. }
            | Self::JoinThread { .. }
            | Self::StartThread { .. }
            | Self::ExpirePoll { .. }
            | Self::VotePoll { .. }
            | Self::Interact { .. }
            | Self::GetPins { .. }
            | Self::PinMessage { .. }
            | Self::UnpinMessage { .. }
            | Self::ForumPosts { .. }
            | Self::ActiveThreads { .. }
            | Self::MarkUnread { .. }
            | Self::LeaveGuild { .. }
            | Self::CloseDm { .. }
            | Self::GetCall { .. }
            | Self::RingCall { .. }
            | Self::StopRinging { .. }
            | Self::GetInvite { .. }
            | Self::GetProfile { .. }
            | Self::GetUser { .. }
            | Self::StickerPacks { .. }
            | Self::GifCategories { .. }
            | Self::TrendingGifs { .. }
            | Self::SearchGifs { .. }
            | Self::SelectGif { .. }
            | Self::GetMentions
            | Self::GetCommands { .. }
            | Self::UpdateSettingsProto { .. }
            | Self::SearchGuild { .. }
            | Self::SearchChannel { .. }
            | Self::AckBulk { .. }
            | Self::UpdateGuildSettings { .. }
            | Self::FinishCheck { .. }
            | Self::CreatePost { .. }
            | Self::TextCheckCode { .. }
            | Self::Raw { .. } => None,
        }
    }

    pub(crate) fn form(&self) -> serde_json::Result<Option<(serde_json::Value, &[Upload])>> {
        let (mut payload, files, known) = if let Self::UploadMessage { message, files, .. } = self {
            (
                serde_json::to_value(message)?,
                files,
                Some(&message.attachments),
            )
        } else if let Self::CreatePost { post, files, .. } = self
            && !files.is_empty()
        {
            (post.body(), files, None)
        } else {
            return Ok(None);
        };
        let attachments: Vec<serde_json::Value> = files
            .iter()
            .enumerate()
            .map(|(index, file)| {
                let mut described = serde_json::json!({"id": index, "filename": file.name});
                if let Some(known) = known.and_then(|known| known.get(index))
                    && let (Some(waveform), Some(described)) =
                        (&known.waveform, described.as_object_mut())
                {
                    described.insert("duration_secs".to_owned(), known.duration_secs.into());
                    described.insert("waveform".to_owned(), waveform.as_str().into());
                }
                described
            })
            .collect();
        let holder = if known.is_none() {
            payload.get_mut("message")
        } else {
            Some(&mut payload)
        };
        if let Some(message) = holder.and_then(serde_json::Value::as_object_mut) {
            message.insert("attachments".to_owned(), attachments.into());
        }
        Ok(Some((payload, files)))
    }

    pub fn reason(&self) -> Option<String> {
        if let Self::Server { reason, .. } = self {
            reason.as_deref().and_then(server::encoded_reason)
        } else {
            None
        }
    }
}

fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~' | b':') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

pub fn route_key(method: Method, path: &str) -> String {
    let path = path.split('?').next().unwrap_or_default();
    let mut key = String::from(method.as_str());
    let mut previous = "";
    let mut major_seen = false;
    for segment in path.split('/').filter(|segment| !segment.is_empty()) {
        key.push('/');
        let is_id = segment.bytes().all(|byte| byte.is_ascii_digit());
        let is_major = matches!(previous, "channels" | "guilds" | "webhooks") && !major_seen;
        if is_id && !is_major {
            key.push_str(":id");
        } else {
            key.push_str(segment);
        }
        if is_id && is_major {
            major_seen = true;
        }
        previous = segment;
    }
    key
}

mod server;
pub use server::{
    BANS_PAGE, ChannelPlace, MemberChange, MovedTo, NewChannel, NewInvite, ServerRequest,
};

#[cfg(test)]
mod tests;
