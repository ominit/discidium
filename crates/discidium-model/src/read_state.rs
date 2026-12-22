use serde::{Deserialize, Deserializer};

use crate::{ChannelId, GuildId, Id, MessageId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entries<T>(pub Vec<T>);

impl<T> Default for Entries<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<'de, T: serde::de::DeserializeOwned> Deserialize<'de> for Entries<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        #[serde(bound = "T: serde::de::DeserializeOwned")]
        enum Shape<T> {
            List(#[serde(deserialize_with = "crate::lenient::vec")] Vec<T>),
            Wrapped {
                #[serde(default, deserialize_with = "crate::lenient::vec")]
                entries: Vec<T>,
            },
        }
        Ok(match Shape::deserialize(deserializer)? {
            Shape::List(entries) | Shape::Wrapped { entries } => Self(entries),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ReadState {
    pub id: Id<ReadState>,
    #[serde(default)]
    pub last_message_id: Option<MessageId>,
    #[serde(default)]
    pub mention_count: Option<u32>,
    #[serde(default)]
    pub read_state_type: Option<u8>,
}

impl ReadState {
    pub fn channel(&self) -> Option<ChannelId> {
        matches!(self.read_state_type, None | Some(0)).then(|| self.id.cast())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ChannelOverride {
    pub channel_id: ChannelId,
    #[serde(default)]
    pub muted: bool,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub mute_config: Option<MuteConfig>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub message_notifications: Option<u8>,
}

impl ChannelOverride {
    pub fn muted_at(&self, now_ms: u64) -> bool {
        self.muted
            && self
                .mute_config
                .as_ref()
                .is_none_or(|config| config.active_at(now_ms))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct MuteConfig {
    #[serde(default)]
    pub end_time: Option<String>,
}

impl MuteConfig {
    pub fn active_at(&self, now_ms: u64) -> bool {
        let Some(end) = self.end_time.as_deref() else {
            return true;
        };
        end.parse::<jiff::Timestamp>()
            .ok()
            .and_then(|end| u64::try_from(end.as_millisecond()).ok())
            .is_none_or(|end| end > now_ms)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct GuildSettings {
    #[serde(default)]
    pub guild_id: Option<GuildId>,
    #[serde(default)]
    pub muted: bool,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub mute_config: Option<MuteConfig>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub message_notifications: Option<u8>,
    #[serde(default)]
    pub suppress_everyone: bool,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub channel_overrides: Vec<ChannelOverride>,
}

impl GuildSettings {
    pub fn muted_at(&self, now_ms: u64) -> bool {
        self.muted
            && self
                .mute_config
                .as_ref()
                .is_none_or(|config| config.active_at(now_ms))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct MessageAck {
    pub channel_id: ChannelId,
    pub message_id: MessageId,
    #[serde(default)]
    pub mention_count: Option<u32>,
}
