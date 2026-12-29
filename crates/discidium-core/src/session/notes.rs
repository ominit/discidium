use std::sync::Arc;
use std::time::Instant;

use discidium_http::Endpoint;
use discidium_model::UserId;
use serde::Deserialize;
use tracing::debug;

use super::{AccountKind, ClientEvent, Error, Session};

#[derive(Deserialize)]
struct Note {
    #[serde(default)]
    note: String,
}

impl Session {
    pub fn load_note(&self, user: UserId) {
        let asked = Instant::now();
        if self.kind() == AccountKind::Bot || !self.shared.cache_mut().ask_note(user, asked) {
            return;
        }
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            let loaded = match shared.request(Endpoint::GetNote { user }).await {
                Ok(response) => response.json::<Note>().map_err(Error::from),
                Err(Error::Http(discidium_http::Error::Api {
                    status: 403 | 404, ..
                })) => Ok(Note {
                    note: String::new(),
                }),
                Err(error) => Err(error),
            };
            match loaded {
                Ok(note) => {
                    shared.cache_mut().finish_note(user, asked, Some(note.note));
                    shared.publish(&ClientEvent::NoteLoaded { user });
                }
                Err(error) => {
                    debug!(%error, "note not loaded");
                    shared.cache_mut().finish_note(user, asked, None);
                }
            }
        });
    }

    pub fn save_note(&self, user: UserId, note: String) {
        let before = self.cache().note(user).map(str::to_owned);
        if before.as_deref() == Some(note.as_str()) {
            return;
        }
        self.shared.cache_mut().set_note(user, note.clone());
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            if let Err(error) = shared.request(Endpoint::SetNote { user, note }).await {
                shared
                    .cache_mut()
                    .set_note(user, before.unwrap_or_default());
                shared.publish(&ClientEvent::RequestFailed {
                    action: "save your note".to_owned(),
                    error: error.to_string(),
                });
            }
        });
    }
}

#[cfg(test)]
mod tests;
