use std::borrow::Cow;

use discidium_core::model::FavoriteGif;
use discidium_core::{Gif, GifQuery};
use rune::{
    Align, Color, Cursor, El, GrowthSpec, ScrollSpec, Side, Tx, col, el, icon, row, text,
    text_input,
};

use super::controls::{at_spot, icon_button, popover, spinner};
use super::palette;
use crate::emoji::{COLUMNS, Choice, Panel, Purpose, Row, Tab};
use crate::gifs::{Shown, columns, shape, to_favorite};
use crate::icons;
use crate::images::Images;
use crate::palette::{BODY, LABEL, NAME, Palette, SMALL, SMALL_STRONG};
use crate::state::State;

const CELL: f32 = 40.0;
const PADDING: f32 = 10.0;
const HEIGHT: f32 = 340.0;
const GAP: f32 = 8.0;
const GIF_WIDTH: f32 = 176.0;
const STICKER: f32 = 84.0;

fn message(label: &str, p: &Palette) -> El {
    col().w_full().h(HEIGHT).center().padding(24.0).child(
        text(label.to_owned())
            .font(SMALL)
            .color(p.muted)
            .wrap()
            .align(Align::Center),
    )
}

fn emoji_grid(panel: &Panel, p: &Palette) -> El {
    let count = panel.rows.len();
    if count == 0 {
        return message("No emoji with that name", p);
    }
    col()
        .key("emoji-grid")
        .w_full()
        .h(HEIGHT)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .key("emoji-rows")
                .w_full()
                .growth(GrowthSpec::default())
                .virtual_rows(
                    count,
                    CELL,
                    |_s: &State, index| Cow::Owned(format!("emoji-row-{index}")),
                    grid_row,
                )
                .virtual_rows_version(panel.query.text.clone()),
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
        .on_visible(move |s: &mut State, visible, _tx| {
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
    const TILE: f32 = 88.0;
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
        .on_visible(move |s: &mut State, visible, _tx| {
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

pub(super) fn favorite_star(key: String, gif: FavoriteGif, favorite: bool, p: &Palette) -> El {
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

fn gif_grid(panel: &Panel, user: bool, images: &Images, p: &Palette) -> El {
    let grid = col()
        .key("gif-grid")
        .w_full()
        .h(HEIGHT)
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
        Shown::Loading => col().w_full().h(HEIGHT).center().child(spinner(24.0, p)),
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
            None => col().w_full().h(HEIGHT).center().child(spinner(24.0, p)),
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
                                    panel.gifs.is_favorite(&gif.url),
                                    p,
                                )
                            }))
                            .on_press(move |s: &mut State| s.pick_gif(index))
                        }),
                )
            })),
    )
}

fn sticker_grid(panel: &Panel, images: &Images, p: &Palette) -> El {
    if panel.stickers.is_empty() {
        return message(
            if panel.query.text.trim().is_empty() {
                "No stickers to use here. Without Nitro, a server's stickers only work in that server."
            } else {
                "No stickers with that name"
            },
            p,
        );
    }
    col()
        .key("sticker-grid")
        .w_full()
        .h(HEIGHT)
        .scroll(ScrollSpec::default())
        .child(
            row().w_full().gap(GAP).flex_wrap().children(
                panel
                    .stickers
                    .iter()
                    .enumerate()
                    .filter_map(|(index, sticker)| Some((index, sticker, sticker.image_url()?)))
                    .map(|(index, sticker, url)| {
                        picture(
                            format!("sticker-{index}"),
                            &sticker.name,
                            &url,
                            (STICKER, STICKER),
                            images,
                            p,
                        )
                        .help(sticker.name.clone())
                        .on_press(move |s: &mut State| s.pick_sticker(index))
                    }),
            ),
        )
}

fn tabs(current: Tab, p: &Palette) -> El {
    let shown = [
        (Tab::Gifs, "picker-gifs", "GIFs"),
        (Tab::Stickers, "picker-stickers", "Stickers"),
        (Tab::Emoji, "picker-emoji", "Emoji"),
    ];
    row()
        .w_full()
        .gap(4.0)
        .children(shown.map(|(tab, key, label)| {
            let selected = tab == current;
            row()
                .key(key)
                .h(30.0)
                .px(12.0)
                .center_y()
                .radius(8.0)
                .fill(if selected {
                    p.selected
                } else {
                    Color::TRANSPARENT
                })
                .hover(p.hover)
                .cursor(Cursor::Pointer)
                .role("tab")
                .label(label)
                .focusable(true)
                .on_press(move |s: &mut State| s.show_picker_tab(tab))
                .child(text(label).font(SMALL_STRONG).color(if selected {
                    p.heading
                } else {
                    p.muted
                }))
        }))
}

fn search(panel: &Panel, p: &Palette) -> El {
    let (key, label) = match panel.tab {
        Tab::Gifs => ("gif-search", "Search GIFs"),
        Tab::Stickers => ("sticker-search", "Search stickers"),
        Tab::Emoji => ("emoji-search", "Search emoji"),
    };
    let tab = panel.tab;
    row()
        .w_full()
        .h(36.0)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .radius(8.0)
        .fill(p.input)
        .child(icon(&icons::SEARCH, 14.0).color(p.faint))
        .child(
            text_input(&panel.query, BODY)
                .single_line()
                .key(key)
                .label(label)
                .placeholder(label, p.faint)
                .color(p.text)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .on_edit(|s: &mut State| s.emoji_field())
                .on_input_key(|s: &mut State, event: &rune::KeyEvent, _tx: &mut Tx| {
                    s.shortcut(event)
                })
                .on_submit(move |s: &mut State, _tx| match tab {
                    Tab::Emoji => s.pick_emoji(None),
                    Tab::Stickers => s.pick_sticker(0),
                    Tab::Gifs => {}
                }),
        )
}

pub(super) fn view(panel: &Panel, user: bool, images: &Images, p: &Palette) -> El {
    let width = CELL * f32::from(u8::try_from(COLUMNS).unwrap_or(u8::MAX)) + 2.0 * PADDING;
    let composing = panel.purpose == Purpose::Compose;
    let mut overlay = popover("emoji-panel", p)
        .w(width)
        .padding(PADDING)
        .gap(8.0)
        .role("dialog")
        .label("Emoji")
        .modal(true, |s: &mut State| s.close_emoji());
    if composing && user {
        overlay = overlay.child(tabs(panel.tab, p));
    }
    overlay = if panel.tab == Tab::Gifs
        && let Some(heading) = panel.gifs.heading()
    {
        overlay.child(
            row()
                .w_full()
                .h(36.0)
                .gap(6.0)
                .center_y()
                .child(
                    icon_button("gif-back", "Back", &icons::ARROW_LEFT, 32.0, p)
                        .on_press(|s: &mut State| s.leave_gifs()),
                )
                .child(text(heading).font(NAME).color(p.heading)),
        )
    } else {
        overlay.child(search(panel, p))
    };
    overlay = overlay.child(match panel.tab {
        Tab::Gifs => gif_grid(panel, user, images, p),
        Tab::Stickers => sticker_grid(panel, images, p),
        Tab::Emoji => emoji_grid(panel, p),
    });
    if composing {
        overlay.anchored("send-button", Side::Top, Align::End, 14.0)
    } else {
        at_spot(overlay, Side::Left)
    }
}

fn grid_row(s: &State, index: usize) -> El {
    let p = palette();
    let Some(line) = s
        .client()
        .and_then(|client| client.emoji.as_ref())
        .and_then(|panel| panel.rows.get(index))
    else {
        return el();
    };
    match line {
        Row::Heading(title) => row()
            .h(CELL)
            .px(4.0)
            .center_y()
            .child(text(title.as_str()).font(LABEL).color(p.muted)),
        Row::Choices(choices) => row()
            .h(CELL)
            .children(choices.iter().map(|choice| cell(choice, &s.images, p))),
    }
}

fn cell(choice: &Choice, images: &Images, p: &Palette) -> El {
    let tag = choice.tag.clone();
    let face = match choice.image.as_deref() {
        None => text(choice.tag.as_str())
            .font(rune::tok::TextStyle::new(24.0, 400.0))
            .color(p.text),
        Some(url) => images.get(url).map_or_else(
            || el().size(28.0, 28.0).radius(6.0).fill(p.selected),
            |image| el().size(28.0, 28.0).pixels(image.pixels()),
        ),
    };
    let wanted = choice.image.clone();
    let name = if choice.locked {
        format!(":{}: needs Nitro here", choice.name)
    } else {
        format!(":{}:", choice.name)
    };
    let cell = el()
        .key(format!("emoji-{}", choice.tag))
        .size(CELL, CELL)
        .center()
        .radius(8.0)
        .hover(p.selected)
        .cursor(if choice.locked {
            Cursor::NotAllowed
        } else {
            Cursor::Pointer
        })
        .opacity(if choice.locked { 0.35 } else { 1.0 })
        .role("button")
        .label(name.clone())
        .help(name)
        .on_press(move |s: &mut State| s.pick_emoji(Some(tag.clone())))
        .child(face);
    match wanted {
        Some(url) => cell.on_visible(move |s: &mut State, visible, _tx| {
            if visible {
                s.images.request(&url, 48.0);
            }
        }),
        None => cell,
    }
}
