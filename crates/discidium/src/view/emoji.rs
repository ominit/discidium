use std::borrow::Cow;

use rune::{
    Align, Color, Cursor, El, GrowthSpec, ScrollSpec, Side, Tx, col, el, icon, row, text,
    text_input,
};

use super::avatar_color;
use super::controls::{at_spot, icon_button, popover};
use super::palette;
use crate::emoji::grid::{Face, HEADING, Row, Shortcut};
use crate::emoji::{
    FIRST_CATEGORY, Panel, Purpose, TONES, Tab, is_category, standard as standard_choice,
};
use crate::format::initials;
use crate::icons;
use crate::images::Images;
use crate::palette::{BADGE, BODY, NAME, Palette, SMALL, SMALL_STRONG};
use crate::state::State;
use crate::state::emoji::GRID as BODY_KEY;

mod gifs;
mod tiles;

pub(super) use gifs::favorite_star;
pub(super) use tiles::emoji_face;
use tiles::{Tile, sticker_face};

const WIDTH: f32 = 498.0;
const HEIGHT: f32 = 484.0;
const PADDING: f32 = 12.0;
const RAIL: f32 = 48.0;
const RAIL_ICON: f32 = 32.0;
const FOOTER: f32 = 48.0;
const HAND: &str = "👏";

fn tabs(current: Tab, p: &Palette) -> El {
    let shown = [
        (Tab::Gifs, "picker-gifs", "GIFs"),
        (Tab::Stickers, "picker-stickers", "Stickers"),
        (Tab::Emoji, "picker-emoji", "Emoji"),
    ];
    row()
        .w_full()
        .gap(8.0)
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
                .child(
                    text(label)
                        .font(NAME)
                        .color(if selected { p.heading } else { p.muted }),
                )
        }))
}

fn search(panel: &Panel, p: &Palette) -> El {
    let (key, label) = match panel.tab {
        Tab::Gifs => ("gif-search", "Search GIFs"),
        Tab::Stickers => ("sticker-search", "Search stickers"),
        Tab::Emoji => ("emoji-search", "Search emoji"),
    };
    let pointed = match panel.tab {
        Tab::Emoji => panel.chosen().map(|choice| choice.names()),
        Tab::Stickers => panel
            .stickers
            .selected()
            .and_then(|at| panel.stickers.item(at))
            .map(|sticker| sticker.name.clone()),
        Tab::Gifs => None,
    };
    let tab = panel.tab;
    row()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(40.0)
        .px(12.0)
        .gap(12.0)
        .center_y()
        .radius(8.0)
        .fill(p.input)
        .border(1.0, p.outline)
        .child(icon(&icons::SEARCH, 16.0).color(p.muted))
        .child(
            text_input(&panel.query, BODY)
                .single_line()
                .key(key)
                .label(label)
                .placeholder(pointed.as_deref().unwrap_or(label), p.faint)
                .color(p.text)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .on_edit(|s: &mut State| s.emoji_field())
                .on_input_change(|s: &mut State, tx: &mut Tx| s.picker_typed(tx))
                .on_input_key(|s: &mut State, event: &rune::KeyEvent, tx: &mut Tx| {
                    s.picker_key(event, tx) || s.input_shortcut(event, tx)
                })
                .on_submit(move |s: &mut State, _tx| match tab {
                    Tab::Emoji => s.pick_emoji(None),
                    Tab::Stickers => s.pick_sticker(None),
                    Tab::Gifs => {}
                }),
        )
}

fn hand(tone: usize) -> Option<&'static emojis::Emoji> {
    emojis::get(HAND)?.with_skin_tone(*TONES.get(tone)?)
}

fn tone_button(panel: &Panel, images: &Images, p: &Palette) -> Option<El> {
    let hand = hand(usize::from(panel.habits.tone))?;
    Some(
        el().key("tone-button")
            .size(40.0, 40.0)
            .radius(8.0)
            .center()
            .fill(if panel.choosing_tone {
                p.selected
            } else {
                Color::TRANSPARENT
            })
            .hover(p.hover)
            .cursor(Cursor::Pointer)
            .role("button")
            .label("Skin tone")
            .help("Skin tone")
            .focusable(true)
            .on_press(|s: &mut State| s.toggle_tones())
            .child(emoji_face(&standard_choice(hand), 28.0, images, p)),
    )
}

fn tones(panel: &Panel, images: &Images, p: &Palette) -> El {
    let names = [
        "Default",
        "Light",
        "Medium light",
        "Medium",
        "Medium dark",
        "Dark",
    ];
    popover("tones", p)
        .padding(4.0)
        .gap(2.0)
        .role("menu")
        .label("Skin tone")
        .modal(true, |s: &mut State| s.toggle_tones())
        .children(
            (0u8..)
                .zip(names)
                .filter_map(|(tone, name)| Some((tone, name, hand(usize::from(tone))?)))
                .map(|(tone, name, hand)| {
                    el().key(format!("tone-{tone}"))
                        .size(36.0, 36.0)
                        .radius(6.0)
                        .center()
                        .fill(if tone == panel.habits.tone {
                            p.selected
                        } else {
                            Color::TRANSPARENT
                        })
                        .hover(p.hover)
                        .cursor(Cursor::Pointer)
                        .role("menuitem")
                        .label(name)
                        .focusable(true)
                        .on_press(move |s: &mut State| s.choose_tone(tone))
                        .child(emoji_face(&standard_choice(hand), 26.0, images, p))
                }),
        )
        .anchored("tone-button", Side::Bottom, Align::Center, 4.0)
}

fn section_face(face: &Face, size: f32, ink: Color, images: &Images) -> El {
    let radius = size / 4.0;
    match face {
        Face::Icon(glyph) => icon(glyph, size * 0.75).color(ink),
        Face::Server { name, icon } => match icon.as_deref().and_then(|url| images.get(url)) {
            Some(image) => el().size(size, size).radius(radius).pixels(image.pixels()),
            None => el()
                .size(size, size)
                .radius(radius)
                .center()
                .fill(avatar_color(name.len() as u64))
                .child(
                    text(initials(name).chars().take(1).collect::<String>())
                        .font(BADGE)
                        .color(Color::WHITE),
                ),
        },
        Face::Picture(url) => {
            let frame = el().size(size, size);
            let Some(url) = url.as_deref() else {
                return frame;
            };
            if let Some(image) = images.get(url) {
                return frame.pixels_fit(image.pixels(), rune::SurfaceFit::Fit);
            }
            match images.animations.get(url) {
                Some(control) => {
                    rune::lottie_static(control.animation(), 0.0, rune::VectorFit::Contain)
                        .size(size, size)
                }
                None => frame
                    .center()
                    .child(icon(&icons::STICKER, size * 0.6).color(ink)),
            }
        }
    }
}

fn shortcut(shortcut: &Shortcut, active: bool, images: &Images, p: &Palette) -> El {
    let id = shortcut.id.clone();
    let wanted = match &shortcut.face {
        Face::Server { icon: url, .. } | Face::Picture(url) => url.clone(),
        Face::Icon(_) => None,
    };
    let button = el()
        .key(format!("shortcut-{id}"))
        .size(RAIL_ICON, RAIL_ICON)
        .radius(8.0)
        .center()
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(shortcut.title.clone())
        .help(shortcut.title.clone())
        .help_side(Side::Left)
        .focusable(true)
        .on_press(move |s: &mut State, tx: &mut Tx| s.jump_to_section(&id, tx))
        .on_visible(move |s: &mut State, visible, tx| {
            tx.live_only();
            if visible && let Some(url) = &wanted {
                s.images.request(url, RAIL_ICON);
            }
        })
        .child(section_face(
            &shortcut.face,
            RAIL_ICON,
            if active { p.heading } else { p.muted },
            images,
        ));
    row()
        .w(RAIL)
        .h(RAIL_ICON)
        .center()
        .child(button)
        .children(active.then(|| {
            el().size(4.0, 20.0)
                .radius(2.0)
                .fill(p.heading)
                .absolute(-2.0, (RAIL_ICON - 20.0) / 2.0)
        }))
}

fn rail(shortcuts: &[Shortcut], top: Option<&str>, images: &Images, p: &Palette) -> El {
    col()
        .key("picker-rail")
        .w(RAIL)
        .h_full()
        .min_h(0.0)
        .py(8.0)
        .gap(8.0)
        .fill(p.sidebar)
        .scroll(ScrollSpec::default())
        .children(
            shortcuts
                .iter()
                .map(|item| shortcut(item, top == Some(item.id.as_str()), images, p)),
        )
}

fn grid<T: Tile>(panel: &Panel, nothing: &str, images: &Images, p: &Palette) -> El {
    let grid = T::grid(panel);
    let count = grid.rows.len();
    let has_items = grid
        .sections
        .iter()
        .any(|section| !section.items.is_empty());
    let headings: Vec<usize> = grid
        .rows
        .iter()
        .enumerate()
        .filter(|(_, row)| matches!(row, Row::Heading { .. }))
        .map(|(index, _)| index)
        .collect();
    let top = grid.top_section().map(|section| section.id.as_str());
    let body = if has_items {
        col()
            .key(BODY_KEY)
            .w_full()
            .h_full()
            .min_h(0.0)
            .pl(8.0)
            .scroll(ScrollSpec::default())
            .child(
                col()
                    .key("picker-rows")
                    .w_full()
                    .growth(GrowthSpec::default())
                    .virtual_rows(count, grid.cell, row_key::<T>, grid_row::<T>)
                    .virtual_rows_version(grid.revision)
                    .virtual_row_heights(row_height::<T>)
                    .virtual_row_heights_version(grid.revision)
                    .virtual_sticky_headers(headings)
                    .on_visible_rows(|s: &mut State, rows| s.picker_scrolled(&rows)),
            )
    } else {
        gifs::message(nothing, p)
    };
    row()
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .child(rail(&grid.shortcuts, top, images, p))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .h_full()
                .min_h(0.0)
                .child(body),
        )
}

fn open_grid<T: Tile>(s: &State) -> Option<&crate::emoji::grid::Grid<T>> {
    Some(T::grid(s.client()?.emoji.as_ref()?))
}

fn row_key<T: Tile>(s: &State, index: usize) -> Cow<'_, str> {
    Cow::Owned(open_grid::<T>(s).map_or_else(String::new, |grid| grid.row_key(index)))
}

fn row_height<T: Tile>(s: &State, index: usize) -> f32 {
    open_grid::<T>(s).map_or(0.0, |grid| grid.row_height(index))
}

fn grid_row<T: Tile>(s: &State, index: usize) -> El {
    let p = palette();
    let Some(grid) = open_grid::<T>(s) else {
        return el();
    };
    let height = grid.row_height(index);
    match grid.rows.get(index) {
        Some(Row::Heading { section, folded }) => {
            let Some(section) = grid.sections.get(*section) else {
                return el();
            };
            let id = section.id.clone();
            row().w_full().h(HEADING).center_y().fill(p.popover).child(
                row()
                    .key(format!("fold-{id}"))
                    .h(24.0)
                    .pr(4.0)
                    .gap(6.0)
                    .center_y()
                    .radius(6.0)
                    .hover(p.hover)
                    .cursor(Cursor::Pointer)
                    .role("button")
                    .label(section.title.clone())
                    .expanded(!folded)
                    .focusable(true)
                    .on_press(move |s: &mut State| s.fold_section(&id))
                    .child(section_face(&section.face, 16.0, p.muted, &s.images))
                    .child(
                        text(section.title.as_str())
                            .font(SMALL_STRONG)
                            .color(p.text)
                            .truncate()
                            .max_w(340.0),
                    )
                    .child(
                        icon(
                            if *folded {
                                &icons::CHEVRON_RIGHT
                            } else {
                                &icons::CHEVRON_DOWN
                            },
                            14.0,
                        )
                        .color(p.muted),
                    ),
            )
        }
        Some(Row::Items { first, .. }) => {
            let selected = grid.selected();
            row().w_full().h(height).gap(T::GAP).items_start().children(
                grid.row_items(*first)
                    .map(|(at, item)| item.tile(at, selected == Some(at), &s.images, p)),
            )
        }
        None => el(),
    }
}

fn footer(panel: &Panel, images: &Images, p: &Palette) -> Option<El> {
    let (corner, face, name, note) = match panel.tab {
        Tab::Gifs => return None,
        Tab::Emoji => {
            let active = panel
                .emoji
                .top_section()
                .is_some_and(|section| is_category(&section.id));
            let jump = icon_button(
                "jump-standard",
                "Standard emoji",
                &icons::EMOJI_SOLID,
                RAIL_ICON,
                p,
            )
            .fill(if active {
                p.selected
            } else {
                Color::TRANSPARENT
            })
            .on_press(|s: &mut State, tx: &mut Tx| s.jump_to_section(FIRST_CATEGORY, tx));
            let choice = panel.chosen()?;
            (
                Some(jump),
                emoji_face(choice, 28.0, images, p),
                choice.names(),
                choice.locked.then_some("Needs Nitro here"),
            )
        }
        Tab::Stickers => {
            let at = panel.stickers.selected()?;
            let sticker = panel.stickers.item(at)?;
            let from = panel.stickers.sections.get(at.section);
            (
                None,
                sticker_face(sticker, 32.0, false, images, p),
                sticker.name.clone(),
                from.map(|section| section.title.as_str())
                    .filter(|title| !title.is_empty()),
            )
        }
    };
    Some(
        row()
            .key("picker-footer")
            .w_full()
            .h(FOOTER)
            .pr(12.0)
            .center_y()
            .fill(p.sidebar)
            .border_sides([1.0, 0.0, 0.0, 0.0], p.separator)
            .child(row().w(RAIL).h_full().center().children(corner))
            .child(row().size(48.0, FOOTER).center().child(face))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .pl(4.0)
                    .child(
                        text(name)
                            .key("picked-name")
                            .font(NAME)
                            .color(p.heading)
                            .truncate(),
                    )
                    .children(
                        note.map(|note| {
                            text(note.to_owned()).font(SMALL).color(p.muted).truncate()
                        }),
                    ),
            ),
    )
}

pub(super) fn view(panel: &Panel, user: bool, images: &Images, p: &Palette) -> El {
    let composing = panel.purpose == Purpose::Compose;
    let mut overlay = popover("emoji-panel", p)
        .w(WIDTH)
        .h(HEIGHT)
        .clip_rounded(10.0)
        .role("dialog")
        .label(if composing {
            "GIFs, stickers and emoji"
        } else {
            "Emoji"
        })
        .modal(true, |s: &mut State| s.close_emoji());
    let mut top = col()
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], p.separator);
    if composing {
        top = top.child(tabs(panel.tab, p));
    }
    let heading = (panel.tab == Tab::Gifs)
        .then(|| panel.gifs.heading())
        .flatten();
    top = top.child(match heading {
        Some(heading) => row()
            .w_full()
            .h(40.0)
            .gap(6.0)
            .center_y()
            .child(
                icon_button("gif-back", "Back", &icons::ARROW_LEFT, 32.0, p)
                    .on_press(|s: &mut State| s.leave_gifs()),
            )
            .child(text(heading).font(NAME).color(p.heading)),
        None => row()
            .w_full()
            .gap(12.0)
            .center_y()
            .child(search(panel, p))
            .children(
                (panel.tab == Tab::Emoji)
                    .then(|| tone_button(panel, images, p))
                    .flatten(),
            ),
    });
    overlay = overlay
        .child(top)
        .child(match panel.tab {
            Tab::Gifs => el()
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .child(gifs::grid(panel, user, images, p)),
            Tab::Stickers => {
                let nothing = if panel.query.text.trim().is_empty() {
                    "There are no stickers to use here."
                } else {
                    "No stickers with that name"
                };
                grid::<discidium_core::model::StickerItem>(panel, nothing, images, p)
            }
            Tab::Emoji => grid::<crate::emoji::Choice>(panel, "No emoji with that name", images, p),
        })
        .children(footer(panel, images, p));
    match panel.purpose {
        Purpose::React(_) | Purpose::Answer(_) => at_spot(overlay, Side::Left),
        Purpose::Profile => overlay.anchored_fit("profile-emoji", Side::Top, Align::End, 10.0),
        Purpose::Compose | Purpose::Edit => {
            overlay.anchored_fit("send-button", Side::Top, Align::End, 14.0)
        }
    }
}

pub(super) fn tone_menu(panel: &Panel, images: &Images, p: &Palette) -> Option<El> {
    panel.choosing_tone.then(|| tones(panel, images, p))
}
