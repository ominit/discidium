use rune::image::Image;
use rune::{Color, El, Tx, col, icon, row, text};

use super::controls::{icon_button, open_url};
use super::message::preview_size;
use crate::icons;
use crate::images::Images;
use crate::palette::{Palette, SMALL_STRONG};
use crate::snapshot::Lightbox;
use crate::state::State;

fn picture<'a>(lightbox: &Lightbox, images: &'a Images) -> Option<&'a Image> {
    let ready = |url: &str| {
        images
            .get(url)
            .filter(|image| image.is_ready() && image.error().is_none())
    };
    ready(&lightbox.image.url).or_else(|| ready(lightbox.preview.as_deref()?))
}

pub fn view(lightbox: &Lightbox, images: &Images, p: &Palette) -> El {
    let loaded = picture(lightbox, images);
    let (width, height) = lightbox.size(loaded.and_then(Image::size));
    let (width, height) = (preview_size(width), preview_size(height));
    let frame = rune::el().size(width, height).radius(6.0);
    let picture = match loaded {
        Some(image) => frame.pixels(image.pixels()),
        None => frame
            .fill(p.card)
            .center()
            .child(super::controls::spinner(28.0, p)),
    };
    let link = lightbox.original.clone().map(|original| {
        row()
            .key("lightbox-original")
            .gap(6.0)
            .center_y()
            .cursor(rune::Cursor::Pointer)
            .role("link")
            .label("Open original")
            .focusable(true)
            .on_press(move |_s: &mut State, tx: &mut Tx| open_url(&original, tx))
            .child(
                text("Open in browser")
                    .font(SMALL_STRONG)
                    .color(Color::WHITE),
            )
            .child(icon(&icons::EXTERNAL, 14.0).color(Color::WHITE))
    });
    col()
        .key("lightbox")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .fill(rune::oklcha(0.1, 0.0, 0.0, 0.88))
        .role("dialog")
        .label(lightbox.name.clone())
        .modal(true, |s: &mut State| s.close_lightbox())
        .on_background_press(|s: &mut State| s.close_lightbox())
        .child(
            col()
                .on_background_press(|_s: &mut State| {})
                .gap(10.0)
                .child(picture)
                .children(link),
        )
        .child(
            icon_button("lightbox-close", "Close", &icons::CLOSE, 40.0, p)
                .fill(p.popover)
                .radius(20.0)
                .pin(None, Some(20.0), Some(20.0), None)
                .on_press(|s: &mut State| s.close_lightbox()),
        )
}

#[cfg(test)]
mod tests;
