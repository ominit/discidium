use serde::{Deserialize, Serialize};

use crate::{GuildId, UserId};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    pub id: UserId,
    pub username: String,
    #[serde(default)]
    pub global_name: Option<String>,
    #[serde(default)]
    pub discriminator: Option<String>,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub bot: bool,
    #[serde(
        default,
        deserialize_with = "crate::lenient::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub premium_type: Option<u8>,
    #[serde(
        default,
        deserialize_with = "crate::lenient::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub primary_guild: Option<PrimaryGuild>,
    #[serde(
        default,
        deserialize_with = "crate::lenient::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub banner: Option<String>,
    #[serde(
        default,
        deserialize_with = "crate::lenient::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub accent_color: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mfa_enabled: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrimaryGuild {
    #[serde(default)]
    pub identity_guild_id: Option<GuildId>,
    #[serde(default)]
    pub identity_enabled: Option<bool>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub badge: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ServerTag {
    pub text: String,
    pub badge: Option<String>,
}

impl User {
    pub fn handle(&self) -> String {
        match self.discriminator.as_deref() {
            Some(number) if !number.trim_matches('0').is_empty() => {
                format!("{}#{number}", self.username)
            }
            Some(_) | None => self.username.clone(),
        }
    }

    pub fn display_name(&self) -> &str {
        self.global_name.as_deref().unwrap_or(&self.username)
    }

    pub fn server_tag(&self) -> Option<ServerTag> {
        let identity = self.primary_guild.as_ref()?;
        if identity.identity_enabled != Some(true) {
            return None;
        }
        let guild = identity.identity_guild_id?;
        Some(ServerTag {
            text: identity.tag.clone().filter(|tag| !tag.is_empty())?,
            badge: identity.badge.as_ref().map(|badge| {
                format!("https://cdn.discordapp.com/clan-badges/{guild}/{badge}.png?size=16")
            }),
        })
    }

    pub fn avatar_url(&self, size: u16) -> Option<String> {
        let hash = self.avatar.as_deref()?;
        Some(format!(
            "https://cdn.discordapp.com/avatars/{}/{hash}.png?size={size}",
            self.id
        ))
    }
}

#[cfg(test)]
mod tests;
