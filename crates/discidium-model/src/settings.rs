use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{GuildId, Status};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuildFolder {
    pub id: Option<i64>,
    pub name: Option<String>,
    pub color: Option<u32>,
    pub guilds: Vec<GuildId>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedStatus(proto::Status);

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserSettings {
    #[serde(default)]
    pub data_version: Option<u32>,
    pub folders: Option<Vec<GuildFolder>>,
    pub custom_status: Option<String>,
    pub custom_status_expires_ms: Option<u64>,
    pub has_status: bool,
    pub status: Option<Status>,
    pub status_expires_ms: Option<u64>,
    pub allows_recording: Option<bool>,
    pub saved_status: SavedStatus,
}

impl UserSettings {
    pub fn from_proto(encoded: &str) -> Option<Self> {
        let bytes = STANDARD.decode(encoded.trim()).ok()?;
        let settings = <proto::Preloaded as prost::Message>::decode(bytes.as_slice()).ok()?;
        let saved_status = settings.status.clone().unwrap_or_default();
        let custom = saved_status.custom_status.as_ref();
        Some(Self {
            data_version: settings.versions.map(|versions| versions.data),
            has_status: settings.status.is_some(),
            status: settings
                .status
                .as_ref()
                .and_then(|status| status.status.as_ref())
                .and_then(|status| Status::from_name(&status.value)),
            status_expires_ms: Some(saved_status.status_expires_at_ms)
                .filter(|expires| *expires > 0),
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
            allows_recording: settings
                .clips
                .and_then(|clips| clips.allow_voice_recording)
                .map(|allowed| allowed.value),
            saved_status: SavedStatus(saved_status),
        })
    }

    pub fn take_status(&mut self, newer: Self) {
        self.allows_recording = newer.allows_recording.or(self.allows_recording);
        if newer.has_status {
            self.has_status = true;
            self.status = newer.status;
            self.status_expires_ms = newer.status_expires_ms;
            self.custom_status = newer.custom_status;
            self.custom_status_expires_ms = newer.custom_status_expires_ms;
            self.saved_status = newer.saved_status;
        }
    }

    pub fn status_only(&self) -> Self {
        Self {
            folders: None,
            has_status: true,
            ..self.clone()
        }
    }

    pub fn custom_activity(&self, now_ms: u64) -> Option<Value> {
        let custom = self.status_proto().custom_status?;
        if (custom.expires_at_ms != 0 && custom.expires_at_ms <= now_ms)
            || (custom.text.is_empty() && custom.emoji_name.is_empty())
        {
            return None;
        }
        let mut activity = serde_json::Map::new();
        activity.insert("type".into(), 4.into());
        activity.insert("name".into(), "Custom Status".into());
        if !custom.text.is_empty() {
            activity.insert("state".into(), custom.text.into());
        }
        if !custom.emoji_name.is_empty() {
            let emoji = if custom.emoji_id == 0 {
                json!({"name": custom.emoji_name})
            } else {
                json!({"name": custom.emoji_name, "id": custom.emoji_id.to_string()})
            };
            activity.insert("emoji".into(), emoji);
        }
        Some(Value::Object(activity))
    }

    fn status_proto(&self) -> proto::Status {
        let mut status = self.saved_status.0.clone();
        if let Some(name) = self.status.and_then(Status::name) {
            status.status = Some(proto::StringValue {
                value: name.to_owned(),
            });
        }
        status.status_expires_at_ms = self.status_expires_ms.unwrap_or_default();
        let saved = status
            .custom_status
            .as_ref()
            .map(|custom| custom.text.as_str())
            .filter(|text| !text.is_empty());
        if saved != self.custom_status.as_deref() {
            status.custom_status = self.custom_status.as_ref().map(|text| proto::CustomStatus {
                text: text.clone(),
                expires_at_ms: self.custom_status_expires_ms.unwrap_or_default(),
                ..proto::CustomStatus::default()
            });
        }
        status
    }

    pub fn to_proto(&self) -> String {
        let settings = proto::Preloaded {
            versions: None,
            status: (self.has_status || self.custom_status.is_some()).then(|| self.status_proto()),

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
                guild_positions: folders
                    .iter()
                    .flat_map(|folder| folder.guilds.iter().map(|id| id.get()))
                    .collect(),
            }),
            clips: None,
        };
        STANDARD.encode(prost::Message::encode_to_vec(&settings))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct LegacyUserSettings {
    #[serde(default, deserialize_with = "crate::lenient::option")]
    pub status: Option<Status>,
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
            data_version: None,
            allows_recording: None,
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
            status: legacy.status.filter(|status| status.name().is_some()),
            status_expires_ms: None,
            saved_status: SavedStatus::default(),
        }
    }
}

pub(crate) use proto::Versions;

mod proto {
    use serde::{Deserialize, Serialize};

    #[derive(Clone, PartialEq, Eq, prost::Message)]
    pub struct Versions {
        #[prost(uint32, tag = "3")]
        pub data: u32,
    }

    #[derive(Clone, PartialEq, Eq, prost::Message)]
    pub struct Preloaded {
        #[prost(message, optional, tag = "1")]
        pub versions: Option<Versions>,
        #[prost(message, optional, tag = "11")]
        pub status: Option<Status>,
        #[prost(message, optional, tag = "14")]
        pub guild_folders: Option<Folders>,
        #[prost(message, optional, tag = "19")]
        pub clips: Option<Clips>,
    }

    #[derive(Clone, PartialEq, Eq, prost::Message)]
    pub struct Clips {
        #[prost(message, optional, tag = "1")]
        pub allow_voice_recording: Option<BoolValue>,
    }

    #[derive(Clone, PartialEq, Eq, prost::Message, Serialize, Deserialize)]
    pub struct Status {
        #[prost(message, optional, tag = "1")]
        pub status: Option<StringValue>,
        #[prost(message, optional, tag = "2")]
        pub custom_status: Option<CustomStatus>,
        #[prost(message, optional, tag = "3")]
        pub show_current_game: Option<BoolValue>,
        #[prost(fixed64, tag = "4")]
        pub status_expires_at_ms: u64,
        #[prost(message, optional, tag = "5")]
        pub status_created_at_ms: Option<UInt64Value>,
    }

    #[derive(Clone, PartialEq, Eq, prost::Message, Serialize, Deserialize)]
    pub struct CustomStatus {
        #[prost(string, tag = "1")]
        pub text: String,
        #[prost(fixed64, tag = "2")]
        pub emoji_id: u64,
        #[prost(string, tag = "3")]
        pub emoji_name: String,
        #[prost(fixed64, tag = "4")]
        pub expires_at_ms: u64,
        #[prost(fixed64, tag = "5")]
        pub created_at_ms: u64,
        #[prost(message, optional, tag = "6")]
        pub label: Option<StringValue>,
    }

    #[derive(Clone, PartialEq, Eq, prost::Message)]
    pub struct Folders {
        #[prost(message, repeated, tag = "1")]
        pub folders: Vec<Folder>,
        #[prost(fixed64, repeated, tag = "2")]
        pub guild_positions: Vec<u64>,
    }

    #[derive(Clone, PartialEq, Eq, prost::Message)]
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

    #[derive(Clone, PartialEq, Eq, prost::Message)]
    pub struct Int64Value {
        #[prost(int64, tag = "1")]
        pub value: i64,
    }

    #[derive(Clone, PartialEq, Eq, prost::Message, Serialize, Deserialize)]
    pub struct UInt64Value {
        #[prost(uint64, tag = "1")]
        pub value: u64,
    }

    #[derive(Clone, PartialEq, Eq, prost::Message, Serialize, Deserialize)]
    pub struct BoolValue {
        #[prost(bool, tag = "1")]
        pub value: bool,
    }

    #[derive(Clone, PartialEq, Eq, prost::Message, Serialize, Deserialize)]
    pub struct StringValue {
        #[prost(string, tag = "1")]
        pub value: String,
    }
}

#[cfg(test)]
mod tests;
