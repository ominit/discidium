use rune::image::Image;
use rune::{El, SurfaceFit, Tx, el, icon};

use crate::icons;
use crate::images::Images;
use crate::palette::Palette;
use crate::snapshot::{Doing, Playing};
use crate::state::{Screen, State};

pub(super) fn local_game(playing: &Playing, s: &State, size: f32, p: &Palette) -> El {
    if s.settings.share_games {
        return cover(playing, &s.images, size, p);
    }
    let cached = playing.game_icon.and_then(|app| s.images.game_icon(app));
    tile(el(), cached, Doing::Playing, size, p)
}

pub(super) fn cover(playing: &Playing, images: &Images, size: f32, p: &Palette) -> El {
    let mut cover = el();
    let picture = if let Some(url) = playing
        .image
        .as_deref()
        .filter(|url| !images.artwork_failed(url))
    {
        let url = url.to_owned();
        let image = images.get(&url);
        cover = cover.key(format!("activity-cover-{url}")).on_visible(
            move |s: &mut State, visible, _tx: &mut Tx| {
                if visible {
                    s.images.request_art(&url);
                }
            },
        );
        image
    } else if let Some(application) = playing.game_icon {
        cover = cover.key(format!("game-art-{application}")).on_visible(
            move |s: &mut State, visible, _tx: &mut Tx| {
                if visible && let Screen::Client(client) = &s.screen {
                    s.images.request_game_icon(&client.session, application);
                }
            },
        );
        images.game_icon(application)
    } else {
        None
    };
    tile(cover, picture, playing.doing, size, p)
}

fn tile(tile: El, picture: Option<&Image>, doing: Doing, size: f32, p: &Palette) -> El {
    let tile = tile.size(size, size).radius(8.0);
    if let Some(image) = picture.filter(|image| image.is_ready()) {
        return tile.pixels_fit(image.pixels(), SurfaceFit::Fill);
    }
    let symbol = if doing == Doing::Listening {
        &icons::MUSIC
    } else {
        &icons::CONSOLE
    };
    tile.center()
        .fill(p.selected)
        .child(icon(symbol, size * 0.5).color(p.muted))
}
