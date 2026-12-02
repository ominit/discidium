use std::fmt::Write as _;

use discidium_model::{ChannelId, GuildId, MessageId};
use serde::{Deserialize, Serialize};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageReference {
    pub message_id: MessageId,
    pub channel_id: ChannelId,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CreateMessage {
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
        message: CreateMessage,
        files: Vec<Upload>,
    },
    AckMessage {
        channel: ChannelId,
        message: MessageId,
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
        recipient: discidium_model::UserId,
        as_bot: bool,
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
        name: String,
    },
    GetPins {
        channel: ChannelId,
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
    JoinInvite {
        code: String,
    },
    UpdateSettingsProto {
        settings: String,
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
    RemoveRelationship {
        user: discidium_model::UserId,
    },
    Raw {
        method: Method,
        path: String,
        body: Option<serde_json::Value>,
    },
}

impl Endpoint {
    pub const fn method(&self) -> Method {
        match self {
            Self::CurrentUser
            | Self::GetMessages { .. }
            | Self::GetGuildChannels { .. }
            | Self::GetPins { .. }
            | Self::GetMessagesAround { .. }
            | Self::ForumPosts { .. }
            | Self::ActiveThreads { .. }
            | Self::SearchGuild { .. }
            | Self::SearchChannel { .. } => Method::Get,
            Self::CreateMessage { .. }
            | Self::UploadMessage { .. }
            | Self::TriggerTyping { .. }
            | Self::AckMessage { .. }
            | Self::MarkUnread { .. }
            | Self::JoinInvite { .. }
            | Self::StartThread { .. }
            | Self::AckBulk { .. } => Method::Post,
            Self::EditMessage { .. }
            | Self::UpdateGuildSettings { .. }
            | Self::UpdateSettingsProto { .. } => Method::Patch,
            Self::AddReaction { .. } | Self::AcceptFriend { .. } | Self::JoinThread { .. } => {
                Method::Put
            }
            Self::OpenDm { .. } => Method::Post,
            Self::DeleteMessage { .. }
            | Self::RemoveReaction { .. }
            | Self::RemoveRelationship { .. }
            | Self::LeaveGuild { .. } => Method::Delete,
            Self::Raw { method, .. } => *method,
        }
    }

    pub fn path(&self) -> String {
        match self {
            Self::CurrentUser => "/users/@me".to_owned(),
            Self::GetMessages {
                channel,
                before,
                limit,
            } => {
                let mut path = format!("/channels/{channel}/messages?limit={limit}");
                if let Some(before) = before {
                    let _ = write!(path, "&before={before}");
                }
                path
            }
            Self::CreateMessage { channel, .. } | Self::UploadMessage { channel, .. } => {
                format!("/channels/{channel}/messages")
            }
            Self::TriggerTyping { channel } => format!("/channels/{channel}/typing"),
            Self::OpenDm { .. } => "/users/@me/channels".to_owned(),
            Self::AckMessage { channel, message } | Self::MarkUnread { channel, message } => {
                format!("/channels/{channel}/messages/{message}/ack")
            }
            Self::LeaveGuild { guild } => format!("/users/@me/guilds/{guild}"),
            Self::JoinInvite { code } => format!("/invites/{}", percent_encode(code)),
            Self::UpdateSettingsProto { .. } => "/users/@me/settings-proto/1".to_owned(),
            Self::EditMessage {
                channel, message, ..
            }
            | Self::DeleteMessage { channel, message } => {
                format!("/channels/{channel}/messages/{message}")
            }
            Self::AddReaction {
                channel,
                message,
                emoji,
            }
            | Self::RemoveReaction {
                channel,
                message,
                emoji,
            } => format!(
                "/channels/{channel}/messages/{message}/reactions/{}/@me",
                percent_encode(emoji)
            ),
            Self::GetGuildChannels { guild } => format!("/guilds/{guild}/channels"),
            Self::AcceptFriend { user } | Self::RemoveRelationship { user } => {
                format!("/users/@me/relationships/{user}")
            }
            Self::AckBulk { .. } => "/read-states/ack-bulk".to_owned(),
            Self::GetPins { channel } => format!("/channels/{channel}/pins"),
            Self::JoinThread { thread } => format!("/channels/{thread}/thread-members/@me"),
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
            Self::UpdateGuildSettings { guild, .. } => {
                format!("/users/@me/guilds/{guild}/settings")
            }
            Self::Raw { path, .. } => path.clone(),
        }
    }

    pub fn body(&self) -> serde_json::Result<Option<String>> {
        match self {
            Self::CreateMessage { message, .. } => serde_json::to_string(message).map(Some),
            Self::AckMessage { .. } => Ok(Some(r#"{"token":null}"#.to_owned())),
            Self::MarkUnread { .. } => Ok(Some(r#"{"manual":true,"mention_count":0}"#.to_owned())),
            Self::LeaveGuild { .. } => Ok(Some(r#"{"lurking":false}"#.to_owned())),
            Self::JoinInvite { .. } => Ok(Some("{}".to_owned())),
            Self::JoinThread { .. } => Ok(None),
            Self::StartThread { name, .. } => serde_json::to_string(
                &serde_json::json!({ "name": name, "auto_archive_duration": 1440 }),
            )
            .map(Some),

            Self::UpdateSettingsProto { settings } => {
                serde_json::to_string(&serde_json::json!({ "settings": settings })).map(Some)
            }

            Self::AcceptFriend { .. } => Ok(Some("{}".to_owned())),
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
            Self::UpdateGuildSettings { settings, .. } => serde_json::to_string(settings).map(Some),

            Self::OpenDm { recipient, as_bot } => {
                let body = if *as_bot {
                    serde_json::json!({ "recipient_id": recipient })
                } else {
                    serde_json::json!({ "recipients": [recipient] })
                };
                serde_json::to_string(&body).map(Some)
            }
            Self::EditMessage { content, .. } => {
                serde_json::to_string(&serde_json::json!({ "content": content })).map(Some)
            }
            Self::Raw {
                body: Some(body), ..
            } => serde_json::to_string(body).map(Some),
            Self::CurrentUser
            | Self::GetMessages { .. }
            | Self::TriggerTyping { .. }
            | Self::DeleteMessage { .. }
            | Self::UploadMessage { .. }
            | Self::AddReaction { .. }
            | Self::RemoveReaction { .. }
            | Self::GetGuildChannels { .. }
            | Self::RemoveRelationship { .. }
            | Self::GetPins { .. }
            | Self::GetMessagesAround { .. }
            | Self::ForumPosts { .. }
            | Self::ActiveThreads { .. }
            | Self::SearchGuild { .. }
            | Self::SearchChannel { .. }
            | Self::Raw { body: None, .. } => Ok(None),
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

#[cfg(test)]
mod tests;
