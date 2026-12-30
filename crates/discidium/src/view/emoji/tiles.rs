use discidium_core::model::StickerItem;
use rune::tok::TextStyle;
use rune::{Cursor, El, el, text};

use crate::emoji::grid::{At, Grid};
use crate::emoji::{Choice, EMOJI_CELL, Panel, STICKER_CELL};
use crate::images::Images;
use crate::palette::{Palette, SMALL};
use crate::state::State;

const EMOJI: f32 = 40.0;
const EMOJI_FONT: TextStyle = TextStyle::new(34.0, 400.0).lh(40.0);
const STICKER: f32 = 96.0;

pub trait Tile: Sized + 'static {
    const GAP: f32;

    fn grid(panel: &Panel) -> &Grid<Self>;
    fn tile(&self, at: At, selected: bool, images: &Images, p: &Palette) -> El;
}

pub(in crate::view) fn emoji_face(choice: &Choice, size: f32, images: &Images, p: &Palette) -> El {
    match choice.image.as_deref() {
        None => {
            let font = TextStyle::new(size * 0.85, 400.0).lh(size);
            text(choice.tag.as_str())
                .font(if size == EMOJI { EMOJI_FONT } else { font })
                .color(p.text)
        }
        Some(url) => images.get(url).map_or_else(
            || el().size(size, size).radius(6.0).fill(p.selected),
            |image| {
                el().size(size, size)
                    .pixels_fit(image.pixels(), rune::SurfaceFit::Fit)
            },
        ),
    }
}

pub fn sticker_face(
    sticker: &StickerItem,
    size: f32,
    moving: bool,
    images: &Images,
    p: &Palette,
) -> El {
    let frame = el().size(size, size);
    let Some(url) = sticker.image_url() else {
        return frame;
    };
    if let Some(image) = images.get(&url) {
        return frame.pixels_fit(image.pixels(), rune::SurfaceFit::Fit);
    }
    match images.animations.get(&url) {
        Some(control) if moving => rune::lottie(control)
            .size(size, size)
            .key(format!("moving-{url}"))
            .on_visible(move |s: &mut State, visible, _tx| s.images.animations.play(&url, visible)),
        Some(control) => {
            rune::lottie_static(control.animation(), 0.0, rune::VectorFit::Contain).size(size, size)
        }
        None => frame
            .radius(8.0)
            .fill(p.selected)
            .center()
            .padding(6.0)
            .child(
                text(sticker.name.as_str())
                    .font(SMALL)
                    .color(p.muted)
                    .truncate(),
            ),
    }
}

fn cell(key: String, label: String, at: At, size: f32) -> El {
    el().key(key)
        .size(size, size)
        .center()
        .radius(6.0)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label)
        .on_hover(move |s: &mut State| s.point_at(at))
}

impl Tile for Choice {
    const GAP: f32 = 0.0;

    fn grid(panel: &Panel) -> &Grid<Self> {
        &panel.emoji
    }

    fn tile(&self, at: At, selected: bool, images: &Images, p: &Palette) -> El {
        let tag = self.tag.clone();
        let label = if self.locked {
            format!(":{}: needs Nitro here", self.name)
        } else {
            format!(":{}:", self.name)
        };
        let mut tile = cell(format!("emoji-{tag}"), label, at, EMOJI_CELL)
            .on_press(move |s: &mut State| s.pick_emoji(Some(tag.clone())))
            .child(emoji_face(self, EMOJI, images, p).opacity(if self.locked {
                0.35
            } else {
                1.0
            }));
        if self.locked {
            tile = tile.cursor(Cursor::NotAllowed);
        }
        if selected {
            tile = tile.fill(p.selected);
        }
        match self.image.clone() {
            Some(url) => tile.on_visible(move |s: &mut State, visible, tx| {
                tx.live_only();
                if visible {
                    s.images.request(&url, EMOJI);
                }
            }),
            None => tile,
        }
    }
}

impl Tile for StickerItem {
    const GAP: f32 = (432.0 - 4.0 * STICKER) / 3.0;

    fn grid(panel: &Panel) -> &Grid<Self> {
        &panel.stickers
    }

    fn tile(&self, at: At, selected: bool, images: &Images, p: &Palette) -> El {
        let id = self.id.map(|id| id.to_string()).unwrap_or_default();
        let sticker = self.clone();
        let mut tile = cell(format!("sticker-{id}"), self.name.clone(), at, STICKER)
            .mb(STICKER_CELL - STICKER)
            .on_press(move |s: &mut State| s.pick_sticker(Some(sticker.clone())))
            .child(sticker_face(self, STICKER - 8.0, selected, images, p));
        if selected {
            tile = tile.fill(p.selected);
        }
        match self.image_url() {
            Some(url) => tile.on_visible(move |s: &mut State, visible, tx| {
                tx.live_only();
                if visible {
                    s.images.request(&url, STICKER);
                }
            }),
            None => tile,
        }
    }
}
