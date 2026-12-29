use rune::{Cursor, El, ScrollSpec, col};

use super::controls::{byline, empty, panel_header, spinner, with_scroll_bar};
use super::message::small_rendered;
use crate::icons;
use crate::images::Images;
use crate::palette::Palette;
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
        .child(byline(&item.author, item.author_color, &item.time, p))
        .child(small_rendered(&item.content, images, p))
}

pub(super) const WIDTH: f32 = 340.0;

pub fn view(pins: Option<&[PinItem]>, online: bool, images: &Images, p: &Palette) -> El {
    let panel = col()
        .key("pins")
        .w(WIDTH)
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
        None if !online => empty(
            &icons::PIN,
            "Not available offline",
            "Connect to Discord to load pinned messages.",
            p,
        ),
        None => col().w_full().grow(1.0).center().child(spinner(24.0, p)),
        Some([]) => empty(
            &icons::PIN,
            "Nothing pinned",
            "This channel doesn't have any pinned messages yet.",
            p,
        ),
        Some(items) => with_scroll_bar(
            col()
                .key("pins-list")
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .padding(12.0)
                .gap(8.0)
                .scroll(ScrollSpec::default())
                .children(items.iter().map(|item| pin(item, images, p))),
            p,
        ),
    })
}
