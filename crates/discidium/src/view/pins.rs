use rune::{Cursor, El, ScrollSpec, col, el, row, text};

use super::message::small_rendered;
use crate::palette::{NAME, Palette, SMALL, TITLE};
use crate::snapshot::PinItem;
use crate::state::State;

fn pin(item: &PinItem, p: &Palette) -> El {
    let id = item.id;
    col()
        .key(format!("pin-{id}"))
        .w_full()
        .padding(10.0)
        .gap(4.0)
        .radius(6.0)
        .fill(p.chat)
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
                            .unwrap_or(p.text),
                    ),
                )
                .child(text(item.time.as_str()).font(SMALL).color(p.faint)),
        )
        .child(small_rendered(&item.content, p))
}

pub fn view(pins: Option<&[PinItem]>, p: &Palette) -> El {
    let mut panel = col()
        .key("pins")
        .w(300.0)
        .h_full()
        .min_h(0.0)
        .fill(p.sidebar)
        .child(
            row()
                .w_full()
                .h(48.0)
                .px(16.0)
                .center_y()
                .justify_between()
                .border_sides([0.0, 0.0, 1.0, 0.0], p.separator)
                .child(text("Pinned messages").font(TITLE).color(p.text))
                .child(
                    el().key("pins-close")
                        .size(24.0, 24.0)
                        .radius(12.0)
                        .center()
                        .hover(p.hover)
                        .cursor(Cursor::Pointer)
                        .role("button")
                        .label("Close pinned messages")
                        .on_press(|s: &mut State| s.toggle_pins())
                        .child(text("✕").font(SMALL).color(p.muted)),
                ),
        );
    let body = col()
        .key("pins-list")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .padding(12.0)
        .gap(8.0)
        .scroll(ScrollSpec::default());
    let body = match pins {
        None => body.child(text("Loading...").font(SMALL).color(p.muted)),
        Some([]) => body.child(
            text("This channel doesn't have any pinned messages yet.")
                .font(SMALL)
                .color(p.muted)
                .wrap(),
        ),
        Some(items) => body.children(items.iter().map(|item| pin(item, p))),
    };
    panel = panel.child(body);
    panel
}
