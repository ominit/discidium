use std::collections::hash_map::Entry;
use std::sync::Arc;

use discidium_core::http::{self, Endpoint};
use discidium_core::model::{Application, Id};
use discidium_core::{Error, Session};
use rune::image::Image;
use serde::Deserialize;

use super::{Images, Reply};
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
        self.show(url, bytes, false, true);
    }

    pub fn artwork_ready(&mut self) -> bool {
        let received = self.receive();
        let before = self.decoding_art.len();
        self.decoding_art
            .retain(|image| !image.is_ready() && image.error().is_none());
        received || self.decoding_art.len() != before
    }

    pub fn artwork_failed(&self, url: &str) -> bool {
        self.failed_art.contains(url) || self.get(url).is_some_and(|image| image.error().is_some())
    }

    pub fn game_icon(&self, application: Id<Application>) -> Option<&Image> {
        self.get(self.game_icons.get(&application)?.as_deref()?)
    }

    pub fn request_game_icon(&mut self, session: &Session, application: Id<Application>) {
        let fetch = &self.fetch;
        if fetch.transport.is_none() {
            return;
        }
        let Entry::Vacant(entry) = self.game_icons.entry(application) else {
            return;
        };
        entry.insert(None);
        let session = session.clone();
        let inbox = fetch.inbox.clone();
        let wake = Arc::clone(&fetch.wake);
        let mut online = fetch.online.subscribe();
        fetch.runtime.spawn(async move {
            if online.wait_for(|ready| *ready).await.is_err() || inbox.is_closed() {
                return;
            }
            let url = tokio::select! {
                () = inbox.closed() => return,
                result = icon_url(&session, application) => result,
            };
            let url = url.map_err(|error| {
                tracing::debug!(%application, %error, "game icon lookup failed");
            });
            let message = Inbox::GameIcon { application, url };
            if inbox
                .send(Reply {
                    message,
                    cached: false,
                })
                .is_ok()
            {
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
