use rune::{Cursor, El, ScrollSpec, col, row, text};

use super::controls::{empty, panel_header, spinner};
use super::message::small_rendered;
use crate::icons;
use crate::images::Images;
use crate::palette::{NAME, Palette, TIME};
use crate::snapshot::PinItem;
use crate::state::State;

fn pin(item: &PinItem, images: &Images, p: &Palette) -> El {
    let id = item.id;
    col()
        .key(format!("pin-{id}"))
        .w_full()
        .padding(12.0)
        .gap(4.0)
        .radius(8.0)
        .fill(p.card)
        .border(1.0, p.separator)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(format!("Jump to {}'s pinned message", item.author))
        .on_press(move |s: &mut State| s.jump_to(id))
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(
                    text(item.author.as_str()).font(NAME).color(
                        item.author_color
                            .and_then(super::discord_color)
                            .unwrap_or(p.heading),
                    ),
                )
                .child(text(item.time.as_str()).font(TIME).color(p.faint)),
        )
        .child(small_rendered(&item.content, images, p))
}

pub fn view(pins: Option<&[PinItem]>, images: &Images, p: &Palette) -> El {
    let panel = col()
        .key("pins")
        .w(340.0)
        .h_full()
        .min_h(0.0)
        .fill(p.sidebar)
        .border_sides([0.0, 0.0, 0.0, 1.0], p.separator)
        .child(panel_header(
            "Pinned messages",
            "pins-close",
            "Close pinned messages",
            p,
            |s: &mut State| s.toggle_pins(),
        ));
    panel.child(match pins {
        None => col().w_full().grow(1.0).center().child(spinner(24.0, p)),
        Some([]) => empty(
            &icons::PIN,
            "Nothing pinned",
            "This channel doesn't have any pinned messages yet.",
            p,
        ),
        Some(items) => col()
            .key("pins-list")
            .w_full()
            .grow(1.0)
            .shrink()
            .min_h(0.0)
            .padding(12.0)
            .gap(8.0)
            .scroll(ScrollSpec::default())
            .children(items.iter().map(|item| pin(item, images, p))),
    })
}
