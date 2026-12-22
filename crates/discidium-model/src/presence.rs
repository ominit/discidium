use serde::{Deserialize, Serialize};

use crate::{GuildId, UserId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Online,
    Idle,
    Dnd,
    Invisible,
    Offline,
    #[serde(other)]
    Unknown,
}

impl Status {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "online" => Self::Online,
            "idle" => Self::Idle,
            "dnd" => Self::Dnd,
            "invisible" => Self::Invisible,
            _ => return None,
        })
    }

    pub const fn name(self) -> Option<&'static str> {
        match self {
            Self::Online => Some("online"),
            Self::Idle => Some("idle"),
            Self::Dnd => Some("dnd"),
            Self::Invisible => Some("invisible"),
            Self::Offline | Self::Unknown => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientStatus {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop: Option<Status>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mobile: Option<Status>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web: Option<Status>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embedded: Option<Status>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresenceUser {
    pub id: UserId,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Presence {
    pub user: PresenceUser,
    pub status: Status,
    #[serde(default)]
    pub client_status: ClientStatus,
    #[serde(default)]
    pub activities: Vec<serde_json::Value>,
    #[serde(default)]
    pub guild_id: Option<GuildId>,
}
