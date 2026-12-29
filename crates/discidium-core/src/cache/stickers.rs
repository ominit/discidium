use discidium_model::StickerPack;

use super::Cache;

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Packs {
    #[serde(skip)]
    asked: bool,
    known: Vec<StickerPack>,
}

impl Cache {
    pub fn sticker_packs(&self) -> &[StickerPack] {
        &self.sticker_packs.known
    }

    pub(crate) const fn ask_sticker_packs(&mut self) -> bool {
        !std::mem::replace(&mut self.sticker_packs.asked, true)
    }

    pub(crate) fn set_sticker_packs(&mut self, packs: Option<Vec<StickerPack>>) {
        self.version = self.version.wrapping_add(1);
        match packs {
            Some(packs) => self.sticker_packs.known = packs,
            None => self.sticker_packs.asked = false,
        }
    }
}
