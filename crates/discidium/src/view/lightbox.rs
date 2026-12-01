use rune::{Color, Cursor, El, Tx, col, el, oklcha, row, text};

use super::message::preview_size;
use crate::images::Images;
use crate::palette::{Palette, SMALL};
use crate::state::{Lightbox, State};

pub fn view(lightbox: &Lightbox, images: &Images, p: &Palette) -> El {
    let width = preview_size(lightbox.image.width);
    let height = preview_size(lightbox.image.height);
    let frame = el().size(width, height).radius(4.0);
    let picture = match images.get(&lightbox.image.url) {
        Some(image) => frame.pixels(image.pixels()),
        None => frame.fill(p.sidebar),
    };
    let original = lightbox.original.clone();
    col()
        .key("lightbox")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .gap(12.0)
        .fill(oklcha(0.1, 0.0, 0.0, 0.85))
        .role("dialog")
        .label(lightbox.name.clone())
        .modal(true, |s: &mut State| s.close_lightbox())
        .child(picture)
        .child(
            row()
                .gap(16.0)
                .center_y()
                .child(text(lightbox.name.as_str()).font(SMALL).color(p.muted))
                .child(
                    row()
                        .key("lightbox-original")
                        .cursor(Cursor::Pointer)
                        .role("link")
                        .label("Open original")
                        .on_press_tx(move |_s: &mut State, tx: &mut Tx| {
                            if let Err(error) = tx.open_url(&original) {
                                tracing::warn!(%error, "could not open the image");
                            }
                        })
                        .child(text("Open original").font(SMALL).color(Color::WHITE)),
                ),
        )
}
