use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{User, UserId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RelationshipKind {
    None,
    Friend,
    Blocked,
    Incoming,
    Outgoing,
    Unknown(u8),
}

impl RelationshipKind {
    pub const fn from_u8(value: u8) -> Self {
        match value {
            0 => Self::None,
            1 => Self::Friend,
            2 => Self::Blocked,
            3 => Self::Incoming,
            4 => Self::Outgoing,
            other => Self::Unknown(other),
        }
    }

    pub const fn as_u8(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Friend => 1,
            Self::Blocked => 2,
            Self::Incoming => 3,
            Self::Outgoing => 4,
            Self::Unknown(other) => other,
        }
    }
}

impl Serialize for RelationshipKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(self.as_u8())
    }
}

impl<'de> Deserialize<'de> for RelationshipKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        u8::deserialize(deserializer).map(Self::from_u8)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relationship {
    pub id: UserId,
    #[serde(rename = "type", default = "no_relationship")]
    pub kind: RelationshipKind,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub user: Option<User>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub nickname: Option<String>,
}

const fn no_relationship() -> RelationshipKind {
    RelationshipKind::None
}
