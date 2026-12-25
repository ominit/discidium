use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use discidium_http::Endpoint;
use discidium_model::gateway::Event;
use discidium_model::{GuildId, ProfileText, User};
use serde_json::{Map, Value, json};

use super::{AccountKind, ClientEvent, Error, Session, Shared};

#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    kind: &'static str,
    bytes: Arc<[u8]>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Picture")
            .field("kind", &self.kind)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

impl Picture {
    pub fn new(bytes: Vec<u8>) -> Option<Self> {
        let kind = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            "image/png"
        } else if bytes.starts_with(b"\xff\xd8\xff") {
            "image/jpeg"
        } else if bytes.starts_with(b"GIF8") {
            "image/gif"
        } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
            "image/webp"
        } else {
            return None;
        };
        Some(Self {
            kind,
            bytes: bytes.into(),
        })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(super) fn data(&self) -> Value {
        json!(format!(
            "data:{};base64,{}",
            self.kind,
            STANDARD.encode(&self.bytes)
        ))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileChanges {
    pub name: Option<Option<String>>,
    pub avatar: Option<Option<Picture>>,
    pub banner: Option<Option<Picture>>,
    pub about: Option<String>,
    pub pronouns: Option<String>,
    pub accent: Option<Option<u32>>,
}

fn picture(change: Option<&Picture>) -> Value {
    change.map_or(Value::Null, Picture::data)
}

impl ProfileChanges {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn bodies(&self, kind: AccountKind) -> (Map<String, Value>, Map<String, Value>) {
        let (mut account, mut profile) = (Map::new(), Map::new());
        if let Some(name) = &self.name {
            account.insert("global_name".to_owned(), json!(name));
        }
        if let Some(avatar) = &self.avatar {
            account.insert("avatar".to_owned(), picture(avatar.as_ref()));
        }
        let texts = match kind {
            AccountKind::User => &mut profile,
            AccountKind::Bot => &mut account,
        };
        if let Some(banner) = &self.banner {
            texts.insert("banner".to_owned(), picture(banner.as_ref()));
        }
        if let Some(about) = &self.about {
            texts.insert("bio".to_owned(), json!(about));
        }
        if let Some(pronouns) = &self.pronouns {
            texts.insert("pronouns".to_owned(), json!(pronouns));
        }
        if let Some(accent) = &self.accent {
            texts.insert("accent_color".to_owned(), json!(accent));
        }
        (account, profile)
    }
}

impl Session {
    pub fn save_profile(&self, guild: Option<GuildId>, changes: &ProfileChanges) {
        let (account, profile) = changes.bodies(self.kind());
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            let problem = save(&shared, guild, account, profile)
                .await
                .err()
                .map(|error| error.to_string());
            shared.publish(&ClientEvent::ProfileSaved { problem });
        });
    }
}

async fn save(
    shared: &Shared,
    guild: Option<GuildId>,
    account: Map<String, Value>,
    profile: Map<String, Value>,
) -> Result<(), Error> {
    if !account.is_empty() {
        let changes = Value::Object(account);
        let response = shared
            .request(Endpoint::EditAccount { guild, changes })
            .await?;
        match guild {
            None => {
                let user: User = response.json()?;
                shared.cache_mut().apply(&Event::UserUpdate(Box::new(user)));
            }
            Some(guild) => {
                let member = response.json()?;
                shared.cache_mut().set_own_member_pictures(guild, member);
            }
        }
    }
    if !profile.is_empty() {
        let changes = Value::Object(profile);
        let text: ProfileText = shared
            .request(Endpoint::EditProfile { guild, changes })
            .await?
            .json()?;
        shared.cache_mut().set_own_profile_text(guild, text);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
