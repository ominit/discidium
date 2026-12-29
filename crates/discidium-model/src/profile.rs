use serde::{Deserialize, Serialize};

use crate::{GuildId, User, UserId};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub user: Option<ProfileUser>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub user_profile: Option<ProfileText>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub guild_member_profile: Option<ProfileText>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub guild_member: Option<ProfileMember>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub badges: Vec<ProfileBadge>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub mutual_guilds: Vec<MutualGuild>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub mutual_friends: Vec<User>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub connected_accounts: Vec<ConnectedAccount>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileUser {
    #[serde(default)]
    pub banner: Option<String>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub accent_color: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileText {
    #[serde(default)]
    pub bio: Option<String>,
    #[serde(default)]
    pub pronouns: Option<String>,
    #[serde(default)]
    pub banner: Option<String>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub accent_color: Option<u32>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub theme_colors: Option<[u32; 2]>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileMember {
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub banner: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileBadge {
    pub description: String,
    #[serde(default)]
    pub icon: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MutualGuild {
    pub id: GuildId,
    #[serde(default)]
    pub nick: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectedAccount {
    #[serde(rename = "type")]
    pub service: String,
    pub name: String,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub id: Option<String>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub verified: Option<bool>,
}

impl ProfileBadge {
    pub fn icon_url(&self) -> Option<String> {
        let icon = self.icon.as_deref()?;
        Some(format!("https://cdn.discordapp.com/badge-icons/{icon}.png"))
    }
}

impl From<ProfileUser> for Profile {
    fn from(user: ProfileUser) -> Self {
        Self {
            user: Some(user),
            ..Self::default()
        }
    }
}

impl Profile {
    fn text(&self, field: impl Fn(&ProfileText) -> Option<&String>) -> Option<&str> {
        [&self.guild_member_profile, &self.user_profile]
            .into_iter()
            .flatten()
            .filter_map(field)
            .map(|text| text.trim())
            .find(|text| !text.is_empty())
    }

    pub fn bio(&self) -> Option<&str> {
        self.text(|profile| profile.bio.as_ref())
    }

    pub fn pronouns(&self) -> Option<&str> {
        self.text(|profile| profile.pronouns.as_ref())
    }

    pub fn accent_color(&self) -> Option<u32> {
        let own = self.user_profile.as_ref();
        own.and_then(|profile| profile.accent_color)
            .or_else(|| self.user.as_ref()?.accent_color)
    }

    pub fn theme_colors(&self) -> Option<[u32; 2]> {
        [&self.guild_member_profile, &self.user_profile]
            .into_iter()
            .flatten()
            .find_map(|profile| profile.theme_colors)
    }

    pub fn banner_url(&self, user: UserId, guild: Option<GuildId>, size: u16) -> Option<String> {
        let here = self
            .guild_member_profile
            .as_ref()
            .and_then(|profile| profile.banner.as_deref());
        if let (Some(guild), Some(banner)) = (guild, here) {
            return Some(format!(
                "https://cdn.discordapp.com/guilds/{guild}/users/{user}/banners/{banner}.png?size={size}"
            ));
        }
        let banner = self
            .user_profile
            .as_ref()
            .and_then(|profile| profile.banner.as_deref())
            .or_else(|| self.user.as_ref()?.banner.as_deref())?;
        Some(format!(
            "https://cdn.discordapp.com/banners/{user}/{banner}.png?size={size}"
        ))
    }
}

#[cfg(test)]
mod tests;
