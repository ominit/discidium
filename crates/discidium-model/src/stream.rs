use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{ChannelId, GuildId, Id, UserId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StreamKey {
    pub guild: Option<GuildId>,
    pub channel: ChannelId,
    pub owner: UserId,
}

impl fmt::Display for StreamKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            guild,
            channel,
            owner,
        } = self;
        match guild {
            Some(guild) => write!(f, "guild:{guild}:{channel}:{owner}"),
            None => write!(f, "call:{channel}:{owner}"),
        }
    }
}

impl FromStr for StreamKey {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let bad = || format!("{text:?} is not a stream key");
        let parts: Vec<&str> = text.split(':').collect();
        let (guild, channel, owner) = match parts.as_slice() {
            ["guild", guild, channel, owner] => {
                let guild = guild.parse().map_err(|_unreadable| bad())?;
                (Some(guild), channel, owner)
            }
            ["call", channel, owner] => (None, channel, owner),
            _ => return Err(bad()),
        };
        Ok(Self {
            guild,
            channel: channel.parse().map_err(|_unreadable| bad())?,
            owner: owner.parse().map_err(|_unreadable| bad())?,
        })
    }
}

impl Serialize for StreamKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for StreamKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct StreamCreate {
    pub stream_key: StreamKey,
    pub rtc_server_id: Id<StreamCreate>,
    #[serde(default)]
    pub rtc_channel_id: Option<ChannelId>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub viewer_ids: Vec<UserId>,
    #[serde(default)]
    pub paused: bool,
}

#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct StreamServer {
    pub stream_key: StreamKey,
    pub token: String,
    #[serde(default)]
    pub endpoint: Option<String>,
}

impl fmt::Debug for StreamServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamServer")
            .field("stream_key", &self.stream_key)
            .field("endpoint", &self.endpoint)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct StreamUpdate {
    pub stream_key: StreamKey,
    #[serde(default)]
    pub viewer_ids: Option<Vec<UserId>>,
    #[serde(default)]
    pub paused: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct StreamDelete {
    pub stream_key: StreamKey,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub unavailable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamEvent {
    Create(StreamCreate),
    Server(StreamServer),
    Update(StreamUpdate),
    Delete(StreamDelete),
}

impl StreamEvent {
    pub const fn key(&self) -> StreamKey {
        match self {
            Self::Create(event) => event.stream_key,
            Self::Server(event) => event.stream_key,
            Self::Update(event) => event.stream_key,
            Self::Delete(event) => event.stream_key,
        }
    }

    pub const fn name(&self) -> &'static str {
        match self {
            Self::Create(_) => "STREAM_CREATE",
            Self::Server(_) => "STREAM_SERVER_UPDATE",
            Self::Update(_) => "STREAM_UPDATE",
            Self::Delete(_) => "STREAM_DELETE",
        }
    }
}

#[cfg(test)]
mod tests;
