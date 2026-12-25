use std::sync::Arc;

use discidium_http::Endpoint;
use discidium_model::{FavoriteGif, FavoriteGifs};

use super::frecency::{FRECENCY_SETTINGS, load};
use super::{ClientEvent, Error, Session, Shared};

impl Session {
    pub fn load_favorite_gifs(&self) {
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            let _turn = shared.frecency.lock().await;
            if let Err(error) = load(&shared).await {
                shared.publish(&ClientEvent::RequestFailed {
                    action: "load your favorite GIFs".to_owned(),
                    error: error.to_string(),
                });
            }
        });
    }

    pub fn set_gif_favorite(&self, gif: FavoriteGif, favorite: bool) {
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            let _turn = shared.frecency.lock().await;
            if let Err(error) = change(&shared, gif, favorite).await {
                shared.publish(&ClientEvent::RequestFailed {
                    action: "change your favorite GIFs".to_owned(),
                    error: error.to_string(),
                });
            }
        });
    }
}

fn keep(shared: &Shared, gifs: FavoriteGifs) {
    shared.cache_mut().set_favorite_gifs(gifs);
    shared.publish(&ClientEvent::FavoriteGifsChanged);
}

async fn change(shared: &Shared, gif: FavoriteGif, favorite: bool) -> Result<(), Error> {
    load(shared).await?;
    let before = shared.cache().favorite_gifs().cloned().unwrap_or_default();
    let after = if favorite {
        before.with(gif).ok_or(Error::TooManyFavorites)?
    } else {
        before.without(&gif.url)
    };
    let settings = after.to_proto();
    keep(shared, after);
    let saved = shared
        .request(Endpoint::UpdateSettingsProto {
            kind: FRECENCY_SETTINGS,
            settings,
            based_on: None,
        })
        .await;
    if let Err(error) = saved {
        keep(shared, before);
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
