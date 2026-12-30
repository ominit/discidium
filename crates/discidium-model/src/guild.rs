use serde::{Deserialize, Deserializer, Serialize};

use crate::{Channel, GuildId, Member, PartialPresence, Role, StickerItem, UserId, VoiceState};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Guild {
    pub id: GuildId,
    pub name: Option<String>,
    pub icon: Option<String>,
    pub channels: Vec<Channel>,
    pub threads: Vec<Channel>,
    pub roles: Vec<Role>,
    pub owner_id: Option<UserId>,
    pub features: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub premium_tier: Option<u8>,
    pub members: Vec<Member>,
    pub emojis: Vec<GuildEmoji>,
    pub stickers: Vec<GuildSticker>,
    pub voice_states: Vec<VoiceState>,
    pub presences: Vec<PartialPresence>,
    pub member_count: Option<u32>,
    pub unavailable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuildEmoji {
    pub id: crate::Id<GuildEmoji>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub animated: bool,
    #[serde(default = "available")]
    pub available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuildSticker {
    #[serde(flatten)]
    pub item: StickerItem,
    #[serde(default)]
    pub tags: String,
    #[serde(default = "available")]
    pub available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerPack {
    pub id: crate::Id<StickerPack>,
    #[serde(default)]
    pub name: String,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub cover_sticker_id: Option<crate::Id<StickerItem>>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub stickers: Vec<GuildSticker>,
}

const fn available() -> bool {
    true
}

impl GuildEmoji {
    pub fn tag(&self) -> String {
        let prefix = if self.animated { "a" } else { "" };
        format!("<{prefix}:{}:{}>", self.name, self.id)
    }
}

impl Guild {
    pub fn icon_url(&self, size: u16) -> Option<String> {
        let hash = self.icon.as_deref()?;
        Some(format!(
            "https://cdn.discordapp.com/icons/{}/{hash}.png?size={size}",
            self.id
        ))
    }
}

#[derive(Deserialize)]
struct Properties {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    owner_id: Option<UserId>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    features: Vec<String>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    premium_tier: Option<u8>,
}

#[derive(Deserialize)]
struct Wire {
    id: GuildId,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    properties: Option<Properties>,
    #[serde(default, deserialize_with = "crate::lenient::text_vec")]
    channels: Vec<Channel>,
    #[serde(default, deserialize_with = "crate::lenient::text_vec")]
    threads: Vec<Channel>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    roles: Vec<Role>,
    #[serde(default)]
    owner_id: Option<UserId>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    features: Vec<String>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    premium_tier: Option<u8>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    members: Vec<Member>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    emojis: Vec<GuildEmoji>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    stickers: Vec<GuildSticker>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    voice_states: Vec<VoiceState>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    presences: Vec<PartialPresence>,
    #[serde(default)]
    member_count: Option<u32>,
    #[serde(default)]
    unavailable: bool,
}

impl<'de> Deserialize<'de> for Guild {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = Wire::deserialize(deserializer)?;
        let (name, icon, owner_id, features, premium_tier) = match wire.properties {
            Some(properties) => (
                properties.name.or(wire.name),
                properties.icon.or(wire.icon),
                properties.owner_id.or(wire.owner_id),
                properties.features,
                properties.premium_tier.or(wire.premium_tier),
            ),
            None => (
                wire.name,
                wire.icon,
                wire.owner_id,
                wire.features,
                wire.premium_tier,
            ),
        };
        let mut channels = wire.channels;
        let mut threads = wire.threads;
        for channel in channels.iter_mut().chain(threads.iter_mut()) {
            channel.guild_id.get_or_insert(wire.id);
        }
        Ok(Self {
            id: wire.id,
            name,
            icon,
            channels,
            threads,
            roles: wire.roles,
            owner_id,
            features,
            premium_tier,
            members: wire.members,
            emojis: wire.emojis,
            stickers: wire.stickers,
            voice_states: wire.voice_states,
            presences: wire.presences,
            member_count: wire.member_count,
            unavailable: wire.unavailable,
        })
    }
}
