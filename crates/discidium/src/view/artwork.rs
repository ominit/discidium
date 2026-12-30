use crate::format::call_time;
use crate::palette::TICKING;
use rune::image::Image;
use rune::{El, SurfaceFit, Tx, el, icon, row, text};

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
    let (symbol, ink) = match doing {
        Doing::Listening => (&icons::MUSIC, p.online),
        Doing::Playing => (&icons::CONSOLE, p.online),
        Doing::Streaming | Doing::Watching | Doing::Competing => (&icons::CONSOLE, p.muted),
    };
    tile.center()
        .fill(p.selected)
        .child(icon(symbol, size * 0.5).color(ink))
}

const BAR: f32 = 3.0;
pub(super) fn progress(
    key: &str,
    since: u64,
    until: u64,
    now: u64,
    p: &Palette,
    wrap: impl FnOnce(El) -> El,
) -> El {
    let length = until.saturating_sub(since);
    let played = now.saturating_sub(since).min(length);
    let part = |ms: u64| std::time::Duration::from_millis(ms).as_secs_f32();
    let share = if length == 0 {
        1.0
    } else {
        part(played) / part(length)
    };
    let time = |ms: u64| text(call_time(ms / 1000)).font(TICKING).color(p.text);
    row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(time(played).key(format!("{key}-played")))
        .child(wrap(
            row()
                .key(format!("{key}-progress"))
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .h(BAR)
                .radius(BAR / 2.0)
                .fill(p.selected)
                .role("progressbar")
                .label("Played")
                .a11y_value(format!(
                    "{} of {}",
                    call_time(played / 1000),
                    call_time(length / 1000)
                ))
                .child(
                    el().w(0.0)
                        .grow(share)
                        .h(BAR)
                        .radius(BAR / 2.0)
                        .fill(p.heading),
                )
                .child(el().w(0.0).grow(1.0 - share).h(BAR)),
        ))
        .child(time(length).key(format!("{key}-length")))
}
