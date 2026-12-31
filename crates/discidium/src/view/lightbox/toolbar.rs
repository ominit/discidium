use std::time::Duration;

use rune::{Cursor, Cx, El, Tx, col, el, icon, row, text};
use rune_kit_core::{ControlSize, Kit, Slider};

use super::copy_image;
use crate::icons;
use crate::palette::{Palette, SMALL_STRONG};
use crate::snapshot::Lightbox;
use crate::state::State;
use crate::state::lightbox::{ImageView, LensMenu, MAX_ZOOM};
use crate::view::controls::{bare_button, icon_button, open_url, switch};

const GRACE: Duration = Duration::from_millis(220);
const WIDTH: f32 = 224.0;
const PADDING: f32 = 14.0;
const ZOOM_STEP: f32 = 0.5;
const FINE_ZOOM: f32 = ZOOM_STEP / 2.0;
const SIZE_STEP: f32 = 10.0;
const TRACK: f32 = WIDTH - 2.0 * PADDING;

fn heading(key: &str, name: &str, value: &str, reset: fn(&mut State), p: &Palette) -> El {
    let action = format!("Reset {}", name.to_lowercase());
    row()
        .w_full()
        .center_y()
        .justify_between()
        .child(text(name.to_owned()).font(SMALL_STRONG).color(p.text))
        .child(
            bare_button(key, &action, 22.0, p)
                .w(58.0)
                .label(format!("{action}, {value}"))
                .on_press(reset)
                .child(text(value.to_owned()).font(SMALL_STRONG).color(p.heading)),
        )
}

fn zoom_controls(zoom: f32, kit: &Kit, p: &Palette) -> El {
    let percentage = format!("{:.0}%", zoom * 100.0);
    col()
        .w_full()
        .child(heading(
            "lightbox-reset",
            "Zoom",
            &percentage,
            State::reset_image_zoom,
            p,
        ))
        .child(
            row()
                .center_y()
                .gap(4.0)
                .child(
                    icon_button("lightbox-zoom-out", "Zoom out", &icons::MINUS, 24.0, p)
                        .disabled(zoom <= 1.0)
                        .opacity(if zoom <= 1.0 { 0.45 } else { 1.0 })
                        .on_press(move |s: &mut State| {
                            s.set_image_zoom(((zoom / FINE_ZOOM).ceil() - 1.0) * FINE_ZOOM)
                        }),
                )
                .child(
                    Slider::new("lightbox-zoom", zoom)
                        .range(1.0..=MAX_ZOOM)
                        .step(ZOOM_STEP)
                        .keyboard_step(FINE_ZOOM)
                        .width(TRACK - 56.0)
                        .control_size(ControlSize::Small)
                        .label("Zoom")
                        .hide_label()
                        .value_text(percentage)
                        .on_change(|s: &mut State, value, _| s.set_image_zoom(value))
                        .build(kit),
                )
                .child(
                    icon_button("lightbox-zoom-in", "Zoom in", &icons::PLUS, 24.0, p)
                        .disabled(zoom >= MAX_ZOOM)
                        .opacity(if zoom >= MAX_ZOOM { 0.45 } else { 1.0 })
                        .on_press(move |s: &mut State| {
                            s.set_image_zoom(((zoom / FINE_ZOOM).floor() + 1.0) * FINE_ZOOM)
                        }),
                ),
        )
}

fn size_controls(size: f32, max: f32, kit: &Kit, p: &Palette) -> El {
    let min = 64.0_f32.min(max);
    let pixels = format!("{size:.0} px");
    col()
        .w_full()
        .child(heading(
            "lightbox-reset-size",
            "Lens size",
            &pixels,
            |s| s.set_lens_size(None),
            p,
        ))
        .child(
            row().h(24.0).center_y().child(
                Slider::new("lightbox-size", size)
                    .range(min..=max)
                    .keyboard_step(SIZE_STEP)
                    .width(TRACK)
                    .control_size(ControlSize::Small)
                    .label("Lens size")
                    .hide_label()
                    .value_text(pixels)
                    .on_change(move |s: &mut State, value, _| {
                        let lower = ((value / SIZE_STEP).floor() * SIZE_STEP).max(min);
                        let upper = ((value / SIZE_STEP).ceil() * SIZE_STEP).min(max);
                        let nearest = if value - lower < upper - value {
                            lower
                        } else {
                            upper
                        };
                        s.set_lens_size(Some(nearest));
                    })
                    .build(kit),
            ),
        )
}

fn settings(view: &ImageView, size: f32, max: f32, p: &Palette) -> El {
    let mut kit = Kit::neutral(true);
    kit.c.bg_accent = p.accent;
    kit.c.knob = p.heading;
    kit.c.layer_03 = p.selected;
    col()
        .key("lightbox-settings")
        .w(WIDTH)
        .role("group")
        .label("Lens settings")
        .on_background_press(|_s: &mut State| {})
        .radius(12.0)
        .padding(PADDING)
        .gap(12.0)
        .fill(p.popover)
        .border(1.0, p.outline)
        .child(zoom_controls(view.zoom, &kit, p))
        .child(size_controls(size, max, &kit, p))
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .child(text("Square lens").font(SMALL_STRONG).color(p.text))
                .child(switch(
                    "lightbox-square",
                    "Square lens",
                    view.square,
                    p,
                    State::toggle_square_lens,
                )),
        )
}

pub(super) fn toolbar(
    open: &Lightbox,
    view: &ImageView,
    ready: bool,
    size: f32,
    max: f32,
    cx: &Cx<State>,
    p: &Palette,
) -> El {
    let feedback = view.copied.and_then(|(copied, until)| {
        (until > cx.unix_ms()).then(|| {
            cx.wake_at_unix(until);
            copied
        })
    });
    let (glyph, label) = match feedback {
        Some(true) => (&icons::CHECK, "Copied"),
        Some(false) => (&icons::ALERT, "Copy failed"),
        None => (&icons::COPY, "Copy image"),
    };
    let pinned = view.settings == LensMenu::Pinned;
    let mut lens = el()
        .key("lightbox-lens-button")
        .size(34.0, 34.0)
        .radius(8.0)
        .center()
        .hover(p.selected)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(if pinned {
            "Unpin lens settings"
        } else {
            "Pin lens settings"
        })
        .focusable(true)
        .hover_delays(Duration::ZERO, GRACE)
        .on_hover_change(|s: &mut State, inside, tx| {
            tx.instant();
            s.hover_lens_settings(LensMenu::Button, inside)
        })
        .on_press(State::pin_lens_settings)
        .child(icon(&icons::SEARCH, 20.0).color(if pinned { p.heading } else { p.text }));
    if pinned {
        lens = lens.fill(p.accent);
    }
    let tools = row()
        .key("lightbox-tools")
        .role("toolbar")
        .label("Image controls")
        .gap(2.0)
        .padding(3.0)
        .radius(12.0)
        .fill(p.popover)
        .border(1.0, p.outline)
        .on_background_press(|_s: &mut State| {})
        .child(lens)
        .child(
            icon_button("lightbox-copy", label, glyph, 34.0, p)
                .disabled(!ready)
                .opacity(if ready { 1.0 } else { 0.5 })
                .on_press(copy_image),
        )
        .children(open.original.clone().map(|original| {
            icon_button(
                "lightbox-original",
                "Open in browser",
                &icons::EXTERNAL,
                34.0,
                p,
            )
            .role("link")
            .on_press(move |_s: &mut State, tx: &mut Tx| open_url(&original, tx))
        }));
    let actions = row()
        .gap(8.0)
        .center_y()
        .children(feedback.map(|_| {
            text(label)
                .font(SMALL_STRONG)
                .color(p.heading)
                .px(10.0)
                .py(6.0)
                .radius(8.0)
                .fill(p.popover)
        }))
        .child(tools)
        .child(
            icon_button("lightbox-close", "Close", &icons::CLOSE, 40.0, p)
                .fill(p.popover)
                .radius(12.0)
                .border(1.0, p.outline)
                .on_press(State::close_lightbox),
        );
    col()
        .pin(None, Some(12.0), Some(12.0), None)
        .w(WIDTH)
        .items_end()
        .child(actions)
        .children((view.settings != LensMenu::Closed).then(|| {
            col()
                .key("lens-hover-area")
                .pt(8.0)
                .hover_delays(Duration::ZERO, GRACE)
                .on_hover_change(|s: &mut State, inside, _tx| {
                    s.hover_lens_settings(LensMenu::Panel, inside)
                })
                .child(settings(view, size, max, p))
        }))
}
