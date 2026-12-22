mod event;

pub use event::{
    ChannelUnread, DebouncedReaction, Event, GuildEmojisUpdate, GuildMemberUpdate, GuildRole,
    GuildRoleDelete, MessageDelete, PassiveUpdate, ReactionAddMany, ReactionChange, Ready,
    SettingsProto, SettingsProtoUpdate, ThreadListSync, ThreadMembersUpdate, TypingStart,
};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use crate::{GuildId, Status};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opcode {
    Dispatch,
    Heartbeat,
    Identify,
    PresenceUpdate,
    VoiceStateUpdate,
    Resume,
    Reconnect,
    RequestGuildMembers,
    InvalidSession,
    Hello,
    HeartbeatAck,
    Unknown(u8),
}

impl Opcode {
    pub const fn from_u8(value: u8) -> Self {
        match value {
            0 => Self::Dispatch,
            1 => Self::Heartbeat,
            2 => Self::Identify,
            3 => Self::PresenceUpdate,
            4 => Self::VoiceStateUpdate,
            6 => Self::Resume,
            7 => Self::Reconnect,
            8 => Self::RequestGuildMembers,
            9 => Self::InvalidSession,
            10 => Self::Hello,
            11 => Self::HeartbeatAck,
            other => Self::Unknown(other),
        }
    }

    pub const fn as_u8(self) -> u8 {
        match self {
            Self::Dispatch => 0,
            Self::Heartbeat => 1,
            Self::Identify => 2,
            Self::PresenceUpdate => 3,
            Self::VoiceStateUpdate => 4,
            Self::Resume => 6,
            Self::Reconnect => 7,
            Self::RequestGuildMembers => 8,
            Self::InvalidSession => 9,
            Self::Hello => 10,
            Self::HeartbeatAck => 11,
            Self::Unknown(other) => other,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct Payload {
    pub op: u8,
    #[serde(default)]
    pub d: Option<Box<RawValue>>,
    #[serde(default)]
    pub s: Option<u64>,
    #[serde(default)]
    pub t: Option<String>,
}

impl Payload {
    pub fn parse(text: &str) -> serde_json::Result<Self> {
        serde_json::from_str(text)
    }

    pub const fn opcode(&self) -> Opcode {
        Opcode::from_u8(self.op)
    }

    pub fn data<'a, T: Deserialize<'a>>(&'a self) -> serde_json::Result<T> {
        let raw = self.d.as_deref().map_or("null", RawValue::get);
        serde_json::from_str(raw)
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Hello {
    pub heartbeat_interval: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PresenceUpdate {
    pub since: Option<u64>,
    pub activities: Vec<serde_json::Value>,
    pub status: Status,
    pub afk: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Identify {
    pub token: String,
    pub properties: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intents: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presence: Option<PresenceUpdate>,
    pub compress: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub large_threshold: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_state: Option<serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Resume {
    pub token: String,
    pub session_id: String,
    pub seq: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RequestGuildMembers {
    pub guild_id: GuildId,
    #[serde(default)]
    pub query: Option<String>,
    pub limit: u32,
    #[serde(default)]
    pub presences: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Heartbeat(Option<u64>),
    Identify(Box<Identify>),
    PresenceUpdate(PresenceUpdate),
    Resume(Resume),
    RequestGuildMembers(RequestGuildMembers),
    Raw { op: u8, d: serde_json::Value },
}

impl Command {
    pub const fn opcode(&self) -> Opcode {
        match self {
            Self::Heartbeat(_) => Opcode::Heartbeat,
            Self::Identify(_) => Opcode::Identify,
            Self::PresenceUpdate(_) => Opcode::PresenceUpdate,
            Self::Resume(_) => Opcode::Resume,
            Self::RequestGuildMembers(_) => Opcode::RequestGuildMembers,
            Self::Raw { op, .. } => Opcode::from_u8(*op),
        }
    }

    pub fn to_json(&self) -> serde_json::Result<String> {
        #[derive(Serialize)]
        struct Out<'a, T: Serialize> {
            op: u8,
            d: &'a T,
        }
        let op = self.opcode().as_u8();
        match self {
            Self::Heartbeat(seq) => serde_json::to_string(&Out { op, d: seq }),
            Self::Identify(identify) => serde_json::to_string(&Out { op, d: identify }),
            Self::PresenceUpdate(presence) => serde_json::to_string(&Out { op, d: presence }),
            Self::Resume(resume) => serde_json::to_string(&Out { op, d: resume }),
            Self::RequestGuildMembers(request) => serde_json::to_string(&Out { op, d: request }),
            Self::Raw { d, .. } => serde_json::to_string(&Out { op, d }),
        }
    }
}

#[cfg(test)]
mod tests;
