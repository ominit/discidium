use rune::image::Image;
use rune::{Chord, ChordKey, ChordMod, Cursor, Cx, El, LiveRegion, Side, SurfaceFit, Tx, col, el};

use super::controls::{at_spot, menu, menu_divider, menu_item, open_url, spinner};
use super::message::preview_size;
use crate::icons;
use crate::images::Images;
use crate::palette::Palette;
use crate::snapshot::Lightbox;
use crate::state::State;
use crate::state::lightbox::{ImageView, picture};

mod toolbar;

const MARGIN: f32 = 16.0;
const STEP: f32 = 1.25;
const COPY: Chord = Chord::new(ChordKey::Char('c')).with(ChordMod::Primary);

fn copy_image(s: &mut State, tx: &mut Tx) {
    s.image_menu(None);
    let Some(open) = s.client().and_then(|client| client.lightbox.as_ref()) else {
        return;
    };
    let Some(image) = picture(open, &s.images) else {
        return;
    };
    let url = open.image.url.clone();
    tx.copy_image_then(image, move |s: &mut State, result, tx| {
        if matches!(result, Err(rune::CopyImageError::Superseded)) {
            return;
        }
        s.image_copied(&url, result.is_ok(), tx.unix_ms().saturating_add(2000));
        if result.is_ok() {
            tx.announce("Image copied", LiveRegion::Polite);
        } else {
            tx.announce("Couldn't copy image", LiveRegion::Assertive);
        }
    });
}

fn actions(open: &Lightbox, view: &ImageView, ready: bool, p: &Palette) -> El {
    let item = |key: &'static str, label: &str, glyph| menu_item(key, label, Some(glyph), false, p);
    let mut list = menu("lightbox-menu", p)
        .label("Image actions")
        .modal(true, |s: &mut State| s.image_menu(None))
        .modal_secondary_repost(true)
        .child(
            item("lightbox-menu-copy", "Copy image", &icons::COPY)
                .disabled(!ready)
                .opacity(if ready { 1.0 } else { 0.5 })
                .on_press(copy_image),
        );
    if let Some(original) = &open.original {
        if view.attachment {
            let (url, name) = (original.clone(), open.name.clone());
            list = list.child(
                item("lightbox-save", "Save image", &icons::DOWNLOAD).on_press(
                    move |s: &mut State, tx: &mut Tx| {
                        s.image_menu(None);
                        s.save_as(url.clone(), name.clone(), tx);
                    },
                ),
            );
        }
        let link = original.clone();
        let url = original.clone();
        list = list
            .child(menu_divider(p))
            .child(
                item("lightbox-copy-link", "Copy media link", &icons::LINK).on_press(
                    move |s: &mut State, tx: &mut Tx| {
                        s.image_menu(None);
                        tx.copy(link.clone());
                    },
                ),
            )
            .child(
                item("lightbox-open", "Open in browser", &icons::EXTERNAL).on_press(
                    move |s: &mut State, tx: &mut Tx| {
                        s.image_menu(None);
                        open_url(&url, tx);
                    },
                ),
            );
    }
    at_spot(list, Side::Bottom)
}

fn lens(
    image: &Image,
    [w, h]: [f32; 2],
    [x, y]: [f32; 2],
    diameter: f32,
    view: &ImageView,
    p: &Palette,
) -> El {
    let radius = diameter / 2.0;
    let corner = if view.square { 0.0 } else { radius };
    let zoom = view.zoom;
    el().key("lightbox-lens")
        .absolute(x - radius, y - radius)
        .size(diameter, diameter)
        .radius(corner)
        .clip_rounded(corner)
        .border(1.0, p.heading)
        .fill(p.rail)
        .child(
            el().key("lightbox-detail")
                .absolute(radius - x * zoom, radius - y * zoom)
                .size(w * zoom, h * zoom)
                .pixels_fit(image.pixels(), SurfaceFit::Fit),
        )
}

pub fn view(open: &Lightbox, view: &ImageView, images: &Images, cx: &Cx<State>, p: &Palette) -> El {
    let loaded = picture(open, images);
    let pixels = loaded.and_then(Image::size);
    let (width, height) = open.size(pixels);
    let [width, height] = [width, height].map(preview_size);
    let [room, total] = cx
        .layout_size(super::ROOT)
        .unwrap_or_else(|| cx.window_size().into());
    let [source_w, source_h] = pixels
        .map(|size| size.map(preview_size))
        .filter(|[w, h]| (w * height - h * width).abs() > 2.0 * width.max(height))
        .unwrap_or([width, height]);
    let fit = ((room - 2.0 * MARGIN).max(1.0).min(width) / source_w)
        .min((total - 2.0 * MARGIN).max(1.0).min(height) / source_h);
    let (w, h) = (source_w * fit, source_h * fit);
    let left = (room - w) / 2.0;
    let max_size = room.min(total);
    let size = view.lens_size.unwrap_or(room / 2.0).min(max_size);
    let frame = el()
        .key("lightbox-image")
        .absolute(left, (total - h) / 2.0)
        .size(w, h)
        .radius(6.0)
        .role("img")
        .label(open.name.clone())
        .on_background_press(|_s: &mut State| {})
        .on_secondary_press(|s: &mut State, press, _| s.image_menu(Some(press.into())));
    let frame = match loaded {
        Some(image) => frame
            .pixels_fit(image.pixels(), SurfaceFit::Fit)
            .focusable(true)
            .cursor(if view.lens.is_some() {
                Cursor::Hidden
            } else {
                Cursor::ZoomIn
            })
            .on_drag(|s: &mut State, drag, tx| {
                s.magnify_image(drag);
                tx.instant();
            })
            .children(view.lens.map(|at| lens(image, [w, h], at, size, view, p))),
        None => frame.fill(p.card).center().child(spinner(28.0, p)),
    };
    col()
        .key("lightbox")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .items_center()
        .fill(rune::oklcha(0.1, 0.0, 0.0, 0.88))
        .role("dialog")
        .label(open.name.clone())
        .modal(true, State::close_lightbox)
        .on_background_press(State::close_lightbox)
        .on_key_preview(|s: &mut State, event, tx: &mut Tx| {
            if COPY.matches_tx(event, tx) {
                if !tx.key_repeat() {
                    copy_image(s, tx);
                }
                return true;
            }
            false
        })
        .child(
            el().key("lightbox-viewport")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .clip_rounded(0.0)
                .on_wheel(|s: &mut State, event, tx| {
                    let steps = event.ticks.unwrap_or(event.dy / 100.0);
                    s.zoom_image(STEP.powf(steps));
                    tx.instant();
                    true
                })
                .child(frame),
        )
        .child(toolbar::toolbar(
            open,
            view,
            loaded.is_some(),
            size,
            max_size,
            cx,
            p,
        ))
        .children(view.menu.then(|| actions(open, view, loaded.is_some(), p)))
}

#[cfg(test)]
mod tests;
