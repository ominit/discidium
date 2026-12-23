use serde::{Deserialize, Serialize};

use crate::{ChannelId, GuildId, Member, UserId};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceState {
    #[serde(default)]
    pub guild_id: Option<GuildId>,
    #[serde(default)]
    pub channel_id: Option<ChannelId>,
    pub user_id: UserId,
    #[serde(default, skip_serializing)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub mute: bool,
    #[serde(default)]
    pub deaf: bool,
    #[serde(default)]
    pub self_mute: bool,
    #[serde(default)]
    pub self_deaf: bool,
    #[serde(default)]
    pub suppress: bool,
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

#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct VoiceServer {
    pub token: String,
    #[serde(default)]
    pub guild_id: Option<GuildId>,
    #[serde(default)]
    pub channel_id: Option<ChannelId>,
    #[serde(default)]
    pub endpoint: Option<String>,
}

impl std::fmt::Debug for VoiceServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VoiceServer")
            .field("endpoint", &self.endpoint)
            .finish_non_exhaustive()
    }
}

impl VoiceState {
    pub const fn muted(&self) -> bool {
        self.mute || self.self_mute || self.suppress
    }

    pub const fn deafened(&self) -> bool {
        self.deaf || self.self_deaf
    }

    pub fn streaming(&self) -> bool {
        self.self_stream == Some(true)
    }
}
