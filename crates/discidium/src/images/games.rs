use std::collections::hash_map::Entry;
use std::sync::Arc;

use discidium_core::http::{self, Endpoint};
use discidium_core::model::{Application, Id};
use discidium_core::{Error, Session};
use rune::image::Image;
use serde::Deserialize;

use super::Images;
use crate::state::Inbox;

#[derive(Deserialize)]
struct Metadata {
    id: Id<Application>,
    icon: Option<String>,
}

async fn icon_url(
    session: &Session,
    application: Id<Application>,
) -> Result<Option<String>, Error> {
    let response = match session
        .request(Endpoint::GetApplicationRpc { application })
        .await
    {
        Err(Error::Http(http::Error::Api { status: 404, .. })) => return Ok(None),
        result => result?,
    };
    let metadata: Metadata = response.json()?;
    let Some(icon) = metadata.icon else {
        return Ok(None);
    };
    let hash = icon.strip_prefix("a_").unwrap_or(&icon);
    if metadata.id != application
        || hash.len() != 32
        || !hash.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Ok(None);
    }
    Ok(Some(format!(
        "https://cdn.discordapp.com/app-icons/{application}/{icon}.png?size=128"
    )))
}

impl Images {
    pub fn artwork_loaded(&mut self, url: String, bytes: Option<Vec<u8>>) {
        let Some(bytes) = bytes else {
            self.failed_art.insert(url);
            return;
        };
        self.loaded(url.clone(), bytes);
        if let Some(image) = self.get(&url).cloned() {
            self.decoding_art.push(image);
        }
    }

    pub fn artwork_ready(&mut self) -> bool {
        let before = self.decoding_art.len();
        self.decoding_art
            .retain(|image| !image.is_ready() && image.error().is_none());
        self.decoding_art.len() != before
    }

    pub fn artwork_failed(&self, url: &str) -> bool {
        self.failed_art.contains(url) || self.get(url).is_some_and(|image| image.error().is_some())
    }

    pub fn game_icon(&self, application: Id<Application>) -> Option<&Image> {
        self.get(self.game_icons.get(&application)?.as_deref()?)
    }

    pub fn request_game_icon(&mut self, session: &Session, application: Id<Application>) {
        let Some(fetch) = &self.fetch else {
            return;
        };
        let Entry::Vacant(entry) = self.game_icons.entry(application) else {
            return;
        };
        entry.insert(None);
        let session = session.clone();
        let inbox = fetch.inbox.clone();
        let wake = Arc::clone(&fetch.wake);
        fetch.runtime.spawn(async move {
            let url = icon_url(&session, application).await.map_err(|error| {
                tracing::debug!(%application, %error, "game icon lookup failed");
            });
            if inbox.send(Inbox::GameIcon { application, url }).is_ok() {
                wake();
            }
        });
    }

    pub fn game_icon_loaded(
        &mut self,
        application: Id<Application>,
        url: Result<Option<String>, ()>,
    ) {
        match url {
            Ok(Some(url)) => {
                self.request_art(&url);
                self.game_icons.insert(application, Some(url));
            }
            Ok(None) => {}
            Err(()) => {
                self.game_icons.remove(&application);
            }
        }
    }
}
