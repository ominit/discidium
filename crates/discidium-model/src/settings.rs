use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;

use crate::GuildId;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GuildFolder {
    pub id: Option<i64>,
    pub name: Option<String>,
    pub color: Option<u32>,
    pub guilds: Vec<GuildId>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UserSettings {
    pub folders: Option<Vec<GuildFolder>>,
    pub custom_status: Option<String>,
    pub custom_status_expires_ms: Option<u64>,
    pub has_status: bool,
}

impl UserSettings {
    pub fn from_proto(encoded: &str) -> Option<Self> {
        let bytes = STANDARD.decode(encoded.trim()).ok()?;
        let settings = <proto::Preloaded as prost::Message>::decode(bytes.as_slice()).ok()?;
        let custom = settings
            .status
            .as_ref()
            .and_then(|status| status.custom_status.as_ref());
        Some(Self {
            has_status: settings.status.is_some(),
            custom_status_expires_ms: custom
                .map(|custom| custom.expires_at_ms)
                .filter(|expires| *expires > 0),
            folders: settings.guild_folders.map(|folders| {
                folders
                    .folders
                    .into_iter()
                    .map(|folder| GuildFolder {
                        id: folder.id.map(|id| id.value),
                        name: folder
                            .name
                            .map(|name| name.value)
                            .filter(|name| !name.is_empty()),
                        color: folder
                            .color
                            .and_then(|color| u32::try_from(color.value).ok()),
                        guilds: folder.guild_ids.into_iter().map(GuildId::new).collect(),
                    })
                    .collect()
            }),
            custom_status: custom
                .map(|custom| custom.text.clone())
                .filter(|text| !text.is_empty()),
        })
    }

    pub fn to_proto(&self) -> String {
        let settings = proto::Preloaded {
            status: (self.has_status || self.custom_status.is_some()).then(|| proto::Status {
                custom_status: Some(proto::CustomStatus {
                    text: self.custom_status.clone().unwrap_or_default(),
                    expires_at_ms: self.custom_status_expires_ms.unwrap_or_default(),
                    ..proto::CustomStatus::default()
                }),
            }),

            guild_folders: self.folders.as_ref().map(|folders| proto::Folders {
                folders: folders
                    .iter()
                    .map(|folder| proto::Folder {
                        guild_ids: folder.guilds.iter().map(|id| id.get()).collect(),
                        id: folder.id.map(|value| proto::Int64Value { value }),
                        name: folder
                            .name
                            .clone()
                            .map(|value| proto::StringValue { value }),
                        color: folder.color.map(|color| proto::UInt64Value {
                            value: u64::from(color),
                        }),
                    })
                    .collect(),
                guild_positions: Vec::new(),
            }),
        };
        STANDARD.encode(prost::Message::encode_to_vec(&settings))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct LegacyUserSettings {
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub guild_folders: Vec<LegacyFolder>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub custom_status: Option<LegacyCustomStatus>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct LegacyFolder {
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub guild_ids: Vec<GuildId>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub id: Option<i64>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub color: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct LegacyCustomStatus {
    #[serde(default)]
    pub text: Option<String>,
}

impl From<LegacyUserSettings> for UserSettings {
    fn from(legacy: LegacyUserSettings) -> Self {
        Self {
            folders: (!legacy.guild_folders.is_empty()).then(|| {
                legacy
                    .guild_folders
                    .into_iter()
                    .map(|folder| GuildFolder {
                        id: folder.id,
                        name: folder.name.filter(|name| !name.is_empty()),
                        color: folder.color,
                        guilds: folder.guild_ids,
                    })
                    .collect()
            }),
            custom_status: legacy
                .custom_status
                .and_then(|status| status.text)
                .filter(|text| !text.is_empty()),
            custom_status_expires_ms: None,
            has_status: true,
        }
    }
}

mod proto {
    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Preloaded {
        #[prost(message, optional, tag = "11")]
        pub status: Option<Status>,
        #[prost(message, optional, tag = "14")]
        pub guild_folders: Option<Folders>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Status {
        #[prost(message, optional, tag = "2")]
        pub custom_status: Option<CustomStatus>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct CustomStatus {
        #[prost(string, tag = "1")]
        pub text: String,
        #[prost(fixed64, tag = "2")]
        pub emoji_id: u64,
        #[prost(string, tag = "3")]
        pub emoji_name: String,
        #[prost(fixed64, tag = "4")]
        pub expires_at_ms: u64,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Folders {
        #[prost(message, repeated, tag = "1")]
        pub folders: Vec<Folder>,
        #[prost(fixed64, repeated, tag = "2")]
        pub guild_positions: Vec<u64>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Folder {
        #[prost(fixed64, repeated, tag = "1")]
        pub guild_ids: Vec<u64>,
        #[prost(message, optional, tag = "2")]
        pub id: Option<Int64Value>,
        #[prost(message, optional, tag = "3")]
        pub name: Option<StringValue>,
        #[prost(message, optional, tag = "4")]
        pub color: Option<UInt64Value>,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct Int64Value {
        #[prost(int64, tag = "1")]
        pub value: i64,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct UInt64Value {
        #[prost(uint64, tag = "1")]
        pub value: u64,
    }

    #[derive(Clone, PartialEq, prost::Message)]
    pub struct StringValue {
        #[prost(string, tag = "1")]
        pub value: String,
    }
}

#[cfg(test)]
mod tests;
