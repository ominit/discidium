use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};

use crate::{Channel, ChannelId, GuildId, Member, MessageCall, MessageId, Poll, RoleId, User};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Attachment {
    pub id: crate::Id<Attachment>,
    pub filename: String,
    pub url: String,
    #[serde(default)]
    pub proxy_url: Option<String>,
    #[serde(default)]
    pub content_type: Option<String>,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(
        default,
        deserialize_with = "crate::lenient::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub duration_secs: Option<f64>,
    #[serde(
        default,
        deserialize_with = "crate::lenient::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub waveform: Option<String>,
}

impl Attachment {
    pub fn levels(&self) -> Vec<u8> {
        self.waveform
            .as_deref()
            .and_then(|waveform| STANDARD.decode(waveform).ok())
            .unwrap_or_default()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub id: MessageId,
    pub channel_id: ChannelId,
    #[serde(default)]
    pub guild_id: Option<GuildId>,
    pub author: User,
    #[serde(default)]
    pub content: String,
    pub timestamp: String,
    #[serde(default)]
    pub edited_timestamp: Option<String>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub embeds: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub mentions: Vec<User>,
    #[serde(default)]
    pub mention_everyone: bool,
    #[serde(default, rename = "type")]
    pub kind: u8,
    #[serde(default)]
    pub nonce: Option<serde_json::Value>,
    #[serde(default)]
    pub referenced_message: Option<Box<Message>>,
    #[serde(default)]
    pub flags: u64,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub reactions: Vec<Reaction>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub sticker_items: Vec<StickerItem>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub mention_roles: Vec<RoleId>,
    #[serde(
        default,
        deserialize_with = "crate::lenient::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub member: Option<Member>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub message_snapshots: Vec<MessageSnapshot>,
    #[serde(
        default,
        deserialize_with = "crate::lenient::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub poll: Option<Poll>,
    #[serde(default)]
    pub components: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub application_id: Option<crate::Id<Application>>,
    #[serde(
        default,
        deserialize_with = "crate::lenient::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub interaction: Option<MessageInteraction>,
    #[serde(
        default,
        deserialize_with = "crate::lenient::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub thread: Option<Box<Channel>>,
    #[serde(
        default,
        deserialize_with = "crate::lenient::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub actor: Option<User>,
    #[serde(
        default,
        deserialize_with = "crate::lenient::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub call: Option<MessageCall>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MessageInteraction {
    #[serde(default)]
    pub name: String,
    pub user: User,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Application {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MessageSnapshot {
    pub message: SnapshotMessage,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SnapshotMessage {
    #[serde(default)]
    pub content: String,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub embeds: Vec<serde_json::Value>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub sticker_items: Vec<StickerItem>,
    #[serde(default)]
    pub components: Vec<serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerItem {
    pub name: String,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub id: Option<crate::Id<StickerItem>>,
    #[serde(default)]
    pub format_type: u8,
}

const LOTTIE: u8 = 3;

impl StickerItem {
    pub fn image_url(&self) -> Option<String> {
        if self.format_type == LOTTIE {
            return Some(format!(
                "https://cdn.discordapp.com/stickers/{}.json",
                self.id?
            ));
        }
        let extension = match self.format_type {
            1 | 2 => "png",
            4 => "gif",
            _ => return None,
        };
        Some(format!(
            "https://media.discordapp.net/stickers/{}.{extension}?size=320",
            self.id?
        ))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ReactionEmoji {
    #[serde(default)]
    pub id: Option<crate::Id<ReactionEmoji>>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub animated: bool,
}

impl ReactionEmoji {
    pub fn same(&self, other: &Self) -> bool {
        match (self.id, other.id) {
            (Some(a), Some(b)) => a == b,
            (None, None) => self.name == other.name,
            (Some(_), None) | (None, Some(_)) => false,
        }
    }

    pub fn route(&self) -> String {
        match (&self.name, self.id) {
            (Some(name), Some(id)) => format!("{name}:{id}"),
            (Some(name), None) => name.clone(),
            (None, Some(id)) => format!("_:{id}"),
            (None, None) => String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReactionCounts {
    #[serde(default)]
    pub burst: u32,
    #[serde(default)]
    pub normal: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reaction {
    #[serde(default)]
    pub count: u32,
    #[serde(default)]
    pub count_details: ReactionCounts,
    #[serde(default)]
    pub me: bool,
    #[serde(default)]
    pub me_burst: bool,
    pub emoji: ReactionEmoji,
}

const EPHEMERAL: u64 = 1 << 6;
pub const VOICE_MESSAGE: u64 = 1 << 13;

impl Message {
    pub const fn is_voice(&self) -> bool {
        self.flags & VOICE_MESSAGE != 0
    }

    pub const fn is_ephemeral(&self) -> bool {
        self.flags & EPHEMERAL != 0
    }

    pub fn nonce_str(&self) -> Option<String> {
        match self.nonce.as_ref()? {
            serde_json::Value::String(s) => Some(s.clone()),
            serde_json::Value::Number(n) => Some(n.to_string()),
            serde_json::Value::Null
            | serde_json::Value::Bool(_)
            | serde_json::Value::Array(_)
            | serde_json::Value::Object(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MessageUpdate {
    pub id: MessageId,
    pub channel_id: ChannelId,
    #[serde(default)]
    pub guild_id: Option<GuildId>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub edited_timestamp: Option<String>,
    #[serde(default)]
    pub attachments: Option<Vec<Attachment>>,
    #[serde(default)]
    pub embeds: Option<Vec<serde_json::Value>>,
    #[serde(default)]
    pub pinned: Option<bool>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub poll: Option<Poll>,
    #[serde(default)]
    pub components: Option<Vec<serde_json::Value>>,
    #[serde(default)]
    pub flags: Option<u64>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub call: Option<MessageCall>,
}

impl MessageUpdate {
    pub fn apply(self, message: &mut Message) {
        if let Some(content) = self.content {
            message.content = content;
        }
        if self.edited_timestamp.is_some() {
            message.edited_timestamp = self.edited_timestamp;
        }
        if let Some(attachments) = self.attachments {
            message.attachments = attachments;
        }
        if let Some(embeds) = self.embeds {
            message.embeds = embeds;
        }
        if let Some(pinned) = self.pinned {
            message.pinned = pinned;
        }
        if self.poll.is_some() {
            message.poll = self.poll;
        }
        if let Some(components) = self.components {
            message.components = components;
        }
        if let Some(flags) = self.flags {
            message.flags = flags;
        }
        if self.call.is_some() {
            message.call = self.call;
        }
    }
}
