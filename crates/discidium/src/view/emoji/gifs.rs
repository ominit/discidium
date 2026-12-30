use discidium_core::model::FavoriteGif;
use discidium_core::{Gif, GifQuery};
use rune::{Align, Color, Cursor, El, ScrollSpec, col, el, icon, row, text};

use super::{BODY_KEY, PADDING, WIDTH};
use crate::emoji::Panel;
use crate::gifs::{Shown, columns, shape, to_favorite};
use crate::icons;
use crate::images::Images;
use crate::palette::{NAME, Palette, SMALL};
use crate::state::State;
use crate::view::controls::spinner;

const GAP: f32 = 8.0;
const GIF_WIDTH: f32 = (WIDTH - 2.0 - 2.0 * PADDING - GAP) / 2.0;

pub(super) fn message(label: &str, p: &Palette) -> El {
    col().w_full().h_full().center().padding(24.0).child(
        text(label.to_owned())
            .font(SMALL)
            .color(p.muted)
            .wrap()
            .align(Align::Center),
    )
}

fn picture(
    key: String,
    label: &str,
    url: &str,
    (width, height): (f32, f32),
    images: &Images,
    p: &Palette,
) -> El {
    let wanted = url.to_owned();
    let size = width.max(height);
    let tile = el()
        .key(key)
        .size(width, height)
        .radius(8.0)
        .fill(p.selected)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label.to_owned())
        .on_visible(move |s: &mut State, visible, tx| {
            tx.live_only();
            if visible {
                s.images.request(&wanted, size);
            }
        });
    match images.get(url) {
        Some(image) => tile.child(el().size(width, height).radius(8.0).pixels(image.pixels())),
        None => tile,
    }
}

fn category(key: &str, name: &str, image: Option<&str>, images: &Images, p: &Palette) -> El {
    const TILE: f32 = 110.0;
    let image = image.filter(|url| url.starts_with("https://"));
    let picture = image.and_then(|url| images.get(url));
    let wanted = image.map(str::to_owned);
    let words = text(name.to_owned()).font(NAME);
    let tile = el()
        .key(key.to_owned())
        .size(GIF_WIDTH, TILE)
        .radius(8.0)
        .clip_rounded(8.0)
        .center()
        .fill(p.selected)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(name.to_owned())
        .focusable(true)
        .on_visible(move |s: &mut State, visible, tx| {
            tx.live_only();
            if visible && let Some(url) = &wanted {
                s.images.request(url, GIF_WIDTH);
            }
        });
    match picture {
        Some(picture) => tile
            .child(
                el().size(GIF_WIDTH, TILE)
                    .pixels_fit(picture.pixels(), rune::SurfaceFit::Fill)
                    .pin(Some(0.0), Some(0.0), None, None),
            )
            .child(
                el().size(GIF_WIDTH, TILE)
                    .fill(p.scrim)
                    .hover(p.shadow)
                    .pin(Some(0.0), Some(0.0), None, None),
            )
            .child(words.color(Color::WHITE)),
        None => tile.hover(p.hover).child(words.color(p.heading)),
    }
}

pub(in crate::view) fn favorite_star(
    key: String,
    gif: FavoriteGif,
    favorite: bool,
    p: &Palette,
) -> El {
    let label = if favorite {
        "Remove from favorites"
    } else {
        "Add to favorites"
    };
    el().key(key)
        .size(28.0, 28.0)
        .radius(8.0)
        .center()
        .fill(p.scrim)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label)
        .help(label)
        .focusable(true)
        .child(icon(&icons::STAR, 17.0).color(if favorite { p.idle } else { Color::WHITE }))
        .group_opacity(if favorite { 1.0 } else { 0.0 }, 1.0)
        .pin(None, Some(6.0), Some(6.0), None)
        .on_press(move |s: &mut State| s.toggle_favorite(gif.clone()))
}

pub(super) fn grid(panel: &Panel, user: bool, images: &Images, p: &Palette) -> El {
    let grid = col()
        .key(BODY_KEY)
        .w_full()
        .h_full()
        .min_h(0.0)
        .padding(PADDING)
        .scroll(ScrollSpec::default());
    let newest = panel
        .gifs
        .favorites()
        .and_then(<[Gif]>::first)
        .map(|gif| gif.image.as_str());
    let trending = panel
        .gifs
        .overview
        .trending
        .first()
        .map(|gif| gif.image.as_str());
    match &panel.gifs.shown {
        Shown::Loading => col().w_full().h_full().center().child(spinner(24.0, p)),
        Shown::Failed(error) => message(&format!("Couldn't load GIFs: {error}"), p),
        Shown::Categories => grid.child(
            row()
                .w_full()
                .gap(GAP)
                .flex_wrap()
                .children(user.then(|| {
                    category("gif-favorites", "Favorites", newest, images, p)
                        .on_press(|s: &mut State| s.browse_favorite_gifs())
                }))
                .child(
                    category("gif-trending", "Trending", trending, images, p)
                        .on_press(|s: &mut State| s.browse_gifs(GifQuery::Trending)),
                )
                .children(panel.gifs.overview.categories.iter().enumerate().map(
                    |(index, found)| {
                        let query = GifQuery::Search(found.name.clone());
                        let key = format!("gif-category-{index}");
                        category(&key, &found.name, Some(&found.src), images, p)
                            .on_press(move |s: &mut State| s.browse_gifs(query.clone()))
                    },
                )),
        ),
        Shown::Gifs(gifs) if gifs.is_empty() => message("No GIFs found", p),
        Shown::Gifs(gifs) => gif_columns(grid, gifs, panel, user, images, p),
        Shown::Favorites => match panel.gifs.favorites() {
            None => col().w_full().h_full().center().child(spinner(24.0, p)),
            Some([]) => message("Press the star on a GIF to keep it here.", p),
            Some(gifs) => gif_columns(grid, gifs, panel, user, images, p),
        },
    }
}

fn gif_columns(
    grid: El,
    gifs: &[Gif],
    panel: &Panel,
    user: bool,
    images: &Images,
    p: &Palette,
) -> El {
    let favorites = matches!(panel.gifs.shown, Shown::Favorites);
    grid.child(
        row()
            .w_full()
            .gap(GAP)
            .items_start()
            .children(columns(gifs, 2).into_iter().map(|column| {
                col().w(GIF_WIDTH).gap(GAP).children(
                    column
                        .into_iter()
                        .filter_map(|index| Some((index, gifs.get(index)?)))
                        .map(|(index, gif)| {
                            picture(
                                format!("gif-{index}"),
                                if gif.title.is_empty() {
                                    "GIF"
                                } else {
                                    &gif.title
                                },
                                &gif.image,
                                (GIF_WIDTH, GIF_WIDTH * shape(gif)),
                                images,
                                p,
                            )
                            .hover_group()
                            .children(user.then(|| {
                                favorite_star(
                                    format!("gif-star-{index}"),
                                    to_favorite(gif),
                                    favorites || panel.gifs.is_favorite(&gif.url),
                                    p,
                                )
                            }))
                            .on_press(move |s: &mut State| s.pick_gif(index))
                        }),
                )
            })),
    )
}
