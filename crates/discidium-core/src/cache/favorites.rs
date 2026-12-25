use discidium_model::gateway::SettingsProtoUpdate;

use super::*;

pub(super) const FRECENCY_SETTINGS: u8 = 2;

impl Cache {
    pub const fn favorite_gifs(&self) -> Option<&FavoriteGifs> {
        self.favorite_gifs.as_ref()
    }

    pub(crate) fn set_favorite_gifs(&mut self, gifs: FavoriteGifs) {
        self.version = self.version.wrapping_add(1);
        self.favorite_gifs = Some(gifs);
    }

    pub(super) fn update_frecency(&mut self, update: &SettingsProtoUpdate) {
        if self.emoji_uses_loaded() {
            self.set_emoji_uses(&update.settings.proto, update.partial);
        }
        if self.favorite_gifs.is_none() {
            return;
        }
        match FavoriteGifs::from_proto(&update.settings.proto) {
            Some(Some(gifs)) => self.favorite_gifs = Some(gifs),
            Some(None) if !update.partial => self.favorite_gifs = Some(FavoriteGifs::default()),
            Some(None) | None => {}
        }
    }
}
