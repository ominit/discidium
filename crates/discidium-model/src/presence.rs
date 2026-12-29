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
    pub const fn active(self) -> bool {
        matches!(self, Self::Online | Self::Dnd | Self::Idle)
    }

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

impl ClientStatus {
    pub fn any_active(&self) -> bool {
        [self.desktop, self.mobile, self.web, self.embedded]
            .into_iter()
            .flatten()
            .any(Status::active)
    }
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

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartialPresence {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<PresenceUser>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_id: Option<UserId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guild_id: Option<GuildId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_status: Option<ClientStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activities: Option<Vec<serde_json::Value>>,
}

impl PartialPresence {
    pub fn id(&self) -> Option<UserId> {
        self.user_id
            .or_else(|| self.user.as_ref().map(|user| user.id))
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MergedPresences {
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub friends: Vec<PartialPresence>,
    #[serde(default, deserialize_with = "crate::lenient::nested_vec")]
    pub guilds: Vec<Vec<PartialPresence>>,
}
