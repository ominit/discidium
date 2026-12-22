use serde::Deserialize;

use crate::{GuildId, User};

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Profile {
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub user_profile: Option<ProfileText>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub guild_member_profile: Option<ProfileText>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub badges: Vec<ProfileBadge>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub mutual_guilds: Vec<MutualGuild>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub mutual_friends: Vec<User>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub connected_accounts: Vec<ConnectedAccount>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ProfileText {
    #[serde(default)]
    pub bio: Option<String>,
    #[serde(default)]
    pub pronouns: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ProfileBadge {
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct MutualGuild {
    pub id: GuildId,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ConnectedAccount {
    #[serde(rename = "type")]
    pub service: String,
    pub name: String,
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
}
