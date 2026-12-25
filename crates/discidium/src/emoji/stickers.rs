use discidium_core::model::{GuildId, StickerItem};
use discidium_core::{Cache, GuildInfo};

use super::grid::{Face, Section};
use super::{BASIC_NITRO, FULL_NITRO, server_section, servers};

fn usable_servers(cache: &Cache, here: Option<GuildId>) -> impl Iterator<Item = &GuildInfo> {
    let everywhere = cache
        .me()
        .is_some_and(|me| !me.bot && matches!(me.premium_type, Some(FULL_NITRO | BASIC_NITRO)));
    servers(cache, here)
        .into_iter()
        .filter(move |guild| everywhere || Some(guild.id) == here)
}

pub fn sections(cache: &Cache, here: Option<GuildId>) -> Vec<Section<StickerItem>> {
    let servers = usable_servers(cache, here).map(|guild| {
        let stickers = guild.stickers.iter().filter(|sticker| sticker.available);
        server_section(
            guild,
            stickers.map(|sticker| sticker.item.clone()).collect(),
        )
    });
    let packs = cache.sticker_packs().iter().map(|pack| {
        let cover = pack
            .stickers
            .iter()
            .find(|sticker| sticker.item.id.is_some() && sticker.item.id == pack.cover_sticker_id)
            .or_else(|| pack.stickers.first());
        Section {
            id: format!("pack-{}", pack.id),
            title: pack.name.clone(),
            face: Face::Picture(cover.and_then(|sticker| sticker.item.image_url())),
            items: pack
                .stickers
                .iter()
                .map(|sticker| sticker.item.clone())
                .collect(),
        }
    });
    servers
        .chain(packs)
        .filter(|section| !section.items.is_empty())
        .collect()
}

pub fn search(cache: &Cache, here: Option<GuildId>, query: &str) -> Vec<StickerItem> {
    let query = query.to_lowercase();
    let has = |text: &str| text.to_lowercase().contains(&query);
    let servers = usable_servers(cache, here)
        .flat_map(|guild| &guild.stickers)
        .filter(|sticker| sticker.available && (has(&sticker.item.name) || has(&sticker.tags)));
    let packs = cache.sticker_packs().iter().flat_map(|pack| {
        let whole = has(&pack.name);
        pack.stickers
            .iter()
            .filter(|sticker| whole || has(&sticker.item.name) || has(&sticker.tags))
            .collect::<Vec<_>>()
    });
    servers
        .chain(packs)
        .map(|sticker| sticker.item.clone())
        .collect()
}
