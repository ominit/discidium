use std::sync::Arc;

use discidium_http::Endpoint;
use discidium_model::StickerPack;
use serde::Deserialize;
use tracing::debug;

use super::{ClientEvent, Session};

#[derive(Deserialize)]
struct Packs {
    #[serde(deserialize_with = "discidium_model::lenient::vec")]
    sticker_packs: Vec<StickerPack>,
}

impl Session {
    pub fn load_sticker_packs(&self) {
        if !self.shared.cache_mut().ask_sticker_packs() {
            return;
        }
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            let locale = shared.locale;
            let loaded = match shared.request(Endpoint::StickerPacks { locale }).await {
                Ok(response) => response.json::<Packs>().map_err(super::Error::from),
                Err(error) => Err(error),
            };
            let packs = loaded
                .map(|packs| packs.sticker_packs)
                .inspect_err(|error| debug!(%error, "sticker packs not loaded"))
                .ok();
            shared.cache_mut().set_sticker_packs(packs);
            shared.publish(&ClientEvent::StickerPacksLoaded);
        });
    }
}

#[cfg(test)]
mod tests;
