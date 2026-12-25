use serde::{Deserialize, Deserializer};

use crate::{ChannelId, GuildId, User};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invite {
    pub code: String,
    pub guild_id: Option<GuildId>,
    pub channel_id: Option<ChannelId>,
    pub inviter: Option<User>,
    pub uses: Option<u32>,
    pub max_uses: Option<u32>,
    pub temporary: bool,
    pub created_at: Option<String>,
    pub expires_at: Option<String>,
}

impl Invite {
    pub fn link(&self) -> String {
        format!("https://discord.gg/{}", self.code)
    }
}

#[derive(Deserialize)]
struct Place<T> {
    id: T,
}

#[derive(Deserialize)]
struct Wire {
    code: String,
    #[serde(default)]
    guild_id: Option<GuildId>,
    #[serde(default)]
    guild: Option<Place<GuildId>>,
    #[serde(default)]
    channel_id: Option<ChannelId>,
    #[serde(default)]
    channel: Option<Place<ChannelId>>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    inviter: Option<User>,
    #[serde(default)]
    uses: Option<u32>,
    #[serde(default)]
    max_uses: Option<u32>,
    #[serde(default)]
    temporary: Option<bool>,
    #[serde(default)]
    created_at: Option<String>,
    #[serde(default)]
    expires_at: Option<String>,
}

impl<'de> Deserialize<'de> for Invite {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = Wire::deserialize(deserializer)?;
        Ok(Self {
            code: wire.code,
            guild_id: wire.guild_id.or_else(|| wire.guild.map(|guild| guild.id)),
            channel_id: wire
                .channel_id
                .or_else(|| wire.channel.map(|channel| channel.id)),
            inviter: wire.inviter,
            uses: wire.uses,
            max_uses: wire.max_uses,
            temporary: wire.temporary.unwrap_or_default(),
            created_at: wire.created_at,
            expires_at: wire.expires_at,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Ban {
    pub user: User,
    #[serde(default)]
    pub reason: Option<String>,
}
