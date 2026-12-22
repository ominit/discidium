use std::borrow::Cow;
use std::fmt;
use std::marker::PhantomData;

use serde::de::{DeserializeOwned, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};

use crate::{ChannelId, GuildId, Id, MessageId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entries<T>(pub Vec<T>);

impl<T> Default for Entries<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for Entries<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(EntriesVisitor(PhantomData))
    }
}

struct EntriesVisitor<T>(PhantomData<T>);

impl<'de, T: DeserializeOwned> Visitor<'de> for EntriesVisitor<T> {
    type Value = Entries<T>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a list, or an object with an entries list")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Self::Value, A::Error> {
        crate::lenient::text_seq(seq).map(Entries)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut entries = Vec::new();
        while let Some(key) = map.next_key::<Cow<'de, str>>()? {
            if key == "entries" {
                entries = map.next_value::<Lenient<T>>()?.0;
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(Entries(entries))
    }
}

#[derive(Deserialize)]
#[serde(bound = "T: DeserializeOwned")]
struct Lenient<T>(#[serde(deserialize_with = "crate::lenient::text_vec")] Vec<T>);

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ReadState {
    pub id: Id<ReadState>,
    #[serde(default)]
    pub last_message_id: Option<MessageId>,
    #[serde(default)]
    pub mention_count: Option<u32>,
    #[serde(default)]
    pub read_state_type: Option<u8>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub flags: Option<u8>,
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
    #[serde(default)]
    pub collapsed: bool,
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
