use serde::{Deserialize, Serialize};

use crate::{ChannelId, GuildId, Member, UserId};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceState {
    #[serde(default)]
    pub guild_id: Option<GuildId>,
    #[serde(default)]
    pub channel_id: Option<ChannelId>,
    pub user_id: UserId,
    #[serde(default)]
    pub mute: bool,
    #[serde(default)]
    pub deaf: bool,
    #[serde(default)]
    pub self_mute: bool,
    #[serde(default)]
    pub self_deaf: bool,
    #[serde(default)]
    pub self_stream: Option<bool>,
    #[serde(default)]
    pub self_video: bool,
    #[serde(
        default,
        deserialize_with = "crate::lenient::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub member: Option<Member>,
}

impl VoiceState {
    pub const fn muted(&self) -> bool {
        self.mute || self.self_mute
    }

    pub const fn deafened(&self) -> bool {
        self.deaf || self.self_deaf
    }

    pub fn streaming(&self) -> bool {
        self.self_stream == Some(true)
    }
}
