use std::sync::{Arc, Weak};
use std::time::Duration;

use discidium_http::Endpoint;
use discidium_model::{EmojiUse, FavoriteGifs, UsedIn};
use serde::Deserialize;
use tokio::time::sleep;
use tracing::debug;

use super::{AccountKind, ClientEvent, Error, Session, Shared, now_ms};
use crate::KeptEmojiUses;

pub(super) const FRECENCY_SETTINGS: u8 = 2;
const SAVE_AFTER_MS: u64 = 24 * 60 * 60 * 1000;
const SETTLE_MS: u64 = 30 * 1000;
const TRIES: usize = 2;

#[derive(Deserialize)]
struct Stored {
    settings: String,
    #[serde(default)]
    out_of_date: bool,
}

impl Session {
    pub fn load_emoji_uses(&self) {
        if self.kind() == AccountKind::Bot || !self.shared.cache_mut().ask_emoji_uses() {
            return;
        }
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            let _turn = shared.frecency.lock().await;
            if let Err(error) = load(&shared).await {
                debug!(%error, "frequently used emoji not loaded");
            }
        });
    }

    pub fn restore_emoji_uses(&self, kept: KeptEmojiUses) {
        self.shared.cache_mut().restore_emoji_uses(kept);
        self.save_emoji_uses_later();
    }

    pub fn note_emoji(&self, keys: Vec<String>, used_in: UsedIn) {
        if keys.is_empty() {
            return;
        }
        let at_ms = now_ms();
        let uses = keys
            .into_iter()
            .map(|key| EmojiUse {
                key,
                used_in,
                at_ms,
            })
            .collect();
        self.shared.cache_mut().note_emoji(uses);
        self.shared.publish(&ClientEvent::EmojiUsesChanged);
        self.save_emoji_uses_later();
    }

    fn save_emoji_uses_later(&self) {
        let mut waiting = self.shared.saving_emoji_uses();
        if waiting.is_some() {
            return;
        }
        let Some(wait) = until_due(&self.shared) else {
            return;
        };
        let shared = Arc::downgrade(&self.shared);
        let task = self
            .runtime
            .spawn(async move { save_when_due(shared, wait).await });
        *waiting = Some(task.abort_handle());
    }
}

fn until_due(shared: &Shared) -> Option<Duration> {
    let oldest = shared.cache().oldest_unsaved_emoji_use()?;
    let due = oldest.saturating_add(SAVE_AFTER_MS);
    Some(Duration::from_millis(
        due.saturating_sub(now_ms()).max(SETTLE_MS),
    ))
}

async fn save_when_due(shared: Weak<Shared>, mut wait: Duration) {
    loop {
        sleep(wait).await;
        let Some(shared) = shared.upgrade() else {
            return;
        };
        let turn = shared.frecency.lock().await;
        let saved = save(&shared).await;
        drop(turn);
        shared.publish(&ClientEvent::EmojiUsesChanged);
        if let Err(error) = &saved {
            debug!(%error, "frequently used emoji not saved");
        }
        match next_save(&shared, saved.is_ok()) {
            Some(next) => wait = next,
            None => return,
        }
    }
}

fn next_save(shared: &Shared, saved: bool) -> Option<Duration> {
    let mut waiting = shared.saving_emoji_uses();
    let next = if saved { until_due(shared) } else { None };
    if next.is_none() {
        *waiting = None;
    }
    drop(waiting);
    next
}

pub(super) async fn load(shared: &Shared) -> Result<(), Error> {
    let loaded = {
        let cache = shared.cache();
        cache.favorite_gifs().is_some() && cache.emoji_uses_loaded()
    };
    if loaded {
        return Ok(());
    }
    let stored: Stored = match shared
        .request(Endpoint::GetSettingsProto {
            kind: FRECENCY_SETTINGS,
        })
        .await
    {
        Ok(response) => response.json()?,
        Err(error) => {
            if matches!(
                error,
                Error::Http(discidium_http::Error::Api {
                    status: 403 | 404,
                    ..
                })
            ) {
                shared
                    .cache_mut()
                    .set_favorite_gifs(FavoriteGifs::default());
                shared.publish(&ClientEvent::FavoriteGifsChanged);
            }
            return Err(error);
        }
    };
    let gifs = FavoriteGifs::from_proto(&stored.settings)
        .ok_or(Error::UnreadableFavorites)?
        .unwrap_or_default();
    {
        let mut cache = shared.cache_mut();
        cache.set_favorite_gifs(gifs);
        cache.set_emoji_uses(&stored.settings, false);
    }
    shared.publish(&ClientEvent::FavoriteGifsChanged);
    shared.publish(&ClientEvent::EmojiUsesChanged);
    Ok(())
}

async fn save(shared: &Shared) -> Result<(), Error> {
    load(shared).await?;
    for _ in 0..TRIES {
        let Some(unsaved) = shared.cache().unsaved_emoji_uses(now_ms()) else {
            return Ok(());
        };
        let stored: Stored = shared
            .request(Endpoint::UpdateSettingsProto {
                kind: FRECENCY_SETTINGS,
                settings: unsaved.settings,
                based_on: unsaved.based_on,
            })
            .await?
            .json()?;
        let mut cache = shared.cache_mut();
        if !stored.out_of_date {
            cache.emoji_uses_saved(unsaved.count);
        }
        cache.set_emoji_uses(&stored.settings, false);
        drop(cache);
        if !stored.out_of_date {
            return Ok(());
        }
    }
    Err(Error::SettingsKeepChanging)
}

#[cfg(test)]
mod tests;
