use discidium_core::model::{ServerTag, Status};
use rune::{Align, Color, Cursor, El, Icon, ScrollFade, Side, Tx, col, el, icon, row, text};
use rune_kit_core::{ScrollBar, ScrollBarStyle};

use super::avatar;
use crate::clock::Moment;
use crate::icons;
use crate::images::Images;
use crate::palette::{BODY, BODY_STRONG, LABEL, NAME, Palette, SMALL, SMALL_STRONG, TIME};
use crate::state::{Spot, State};

mod mention;
mod status;
mod status_line;
mod submenu;

pub(super) use mention::{mention, with_mentions};
pub(super) use status::{
    minimum_device_room, platform_badges, platform_badges_within, status_glyph,
};
pub(super) use status_line::status_line;
pub(super) use submenu::Branch;

const LIST_FADE: f32 = 24.0;
const SPOT: &str = "popover-spot";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tone {
    Primary,
    Secondary,
    Danger,
}

pub(super) fn button(key: impl Into<String>, label: &str, tone: Tone, p: &Palette) -> El {
    marked_button(key, label, None, tone, p)
}

pub(super) fn marked_button(
    key: impl Into<String>,
    label: &str,
    glyph: Option<&'static Icon>,
    tone: Tone,
    p: &Palette,
) -> El {
    let (fill, ink) = match tone {
        Tone::Primary => (p.accent, Color::WHITE),
        Tone::Secondary => (p.selected, p.text),
        Tone::Danger => (p.danger, Color::WHITE),
    };
    row()
        .key(key.into())
        .h(34.0)
        .px(14.0)
        .gap(6.0)
        .center()
        .radius(8.0)
        .fill(fill)
        .hover(p.hover)
        .press(p.selected)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .children(glyph.map(|glyph| icon(glyph, 14.0).color(ink)))
        .child(text(label.to_owned()).font(SMALL_STRONG).color(ink))
}

pub(super) fn text_button(key: impl Into<String>, label: &str, p: &Palette) -> El {
    row()
        .key(key.into())
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .hover_group()
        .child(
            text(label.to_owned())
                .font(SMALL_STRONG)
                .color(p.link)
                .group_color(p.heading),
        )
}

pub(super) fn bare_button(key: impl Into<String>, label: &str, size: f32, p: &Palette) -> El {
    el().key(key.into())
        .size(size, size)
        .radius(8.0)
        .center()
        .hover(p.hover)
        .press(p.selected)
        .hover_group()
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label.to_owned())
        .help(label.to_owned())
        .focusable(true)
}

pub(super) fn icon_button(
    key: impl Into<String>,
    label: &str,
    glyph: &'static Icon,
    size: f32,
    p: &Palette,
) -> El {
    bare_button(key, label, size, p).child(
        icon(glyph, (size * 0.62).round())
            .color(p.muted)
            .group_color(p.heading),
    )
}

pub(super) fn with_scroll_bar(pane: El, p: &Palette) -> El {
    pane.scroll_bar_styled(ScrollBarStyle::native(p.faint.alpha(0.6), p.muted).inside())
}

pub(super) fn side_list(pane: El, p: &Palette) -> El {
    with_scroll_bar(
        pane.scroll_fade(ScrollFade::strength(LIST_FADE).linear().end_only()),
        p,
    )
}

pub(super) fn radio(key: impl Into<String>, label: &str, chosen: bool, p: &Palette) -> El {
    row()
        .key(key.into())
        .w_full()
        .h(36.0)
        .px(10.0)
        .gap(10.0)
        .center_y()
        .radius(8.0)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("radio")
        .label(label.to_owned())
        .checked(chosen)
        .focusable(true)
        .child(
            el().size(16.0, 16.0)
                .radius(8.0)
                .center()
                .border(1.5, if chosen { p.accent } else { p.faint })
                .children(chosen.then(|| el().size(8.0, 8.0).radius(4.0).fill(p.accent))),
        )
        .child(
            text(label.to_owned())
                .font(BODY)
                .color(if chosen { p.heading } else { p.text })
                .truncate()
                .shrink()
                .min_w(0.0),
        )
}

pub(super) fn section(label: &str, p: &Palette) -> El {
    text(label.to_owned()).font(LABEL).color(p.muted)
}

pub(super) fn divider(p: &Palette) -> El {
    el().w_full().h(1.0).fill(p.separator)
}

#[derive(Clone, Copy)]
pub(super) struct Ring {
    pub rest: Color,
    pub hovered: Color,
}

impl From<Color> for Ring {
    fn from(color: Color) -> Self {
        Self {
            rest: color,
            hovered: color,
        }
    }
}

pub(super) fn status_dot(status: Status, size: f32, ring: impl Into<Ring>, p: &Palette) -> El {
    let ring = ring.into();
    let cutout = || el().fill(ring.rest).group_fill(ring.hovered);
    let inner = el()
        .size(size, size)
        .radius(size / 2.0)
        .fill(p.status(status))
        .role("img")
        .label(crate::format::status_label(status));
    let inner = match status {
        Status::Online => inner,
        Status::Idle => inner.child(
            cutout()
                .size(size * 0.7, size * 0.7)
                .radius(size * 0.35)
                .absolute(-size * 0.08, -size * 0.08),
        ),
        Status::Dnd => inner
            .center()
            .child(cutout().size(size * 0.58, size * 0.2).radius(size * 0.1)),
        Status::Invisible | Status::Offline | Status::Unknown => inner
            .center()
            .child(cutout().size(size * 0.46, size * 0.46).radius(size * 0.23)),
    };
    cutout()
        .size(size + 6.0, size + 6.0)
        .radius(size / 2.0 + 3.0)
        .center()
        .child(inner.clip_rounded(size / 2.0))
}

pub(super) struct Face<'a> {
    pub initials: &'a str,
    pub seed: u64,
    pub image: Option<&'a rune::image::Image>,
    pub status: Option<Status>,
}

pub(super) fn face(face: &Face<'_>, size: f32, ring: impl Into<Ring>, p: &Palette) -> El {
    let picture = avatar(face.initials, face.seed, size, face.image);
    let Some(status) = face.status.filter(|status| *status != Status::Unknown) else {
        return picture;
    };
    let dot = (size * 0.31).round().max(8.0);
    el().size(size, size)
        .child(picture)
        .child(status_dot(status, dot, ring, p).absolute(size - dot - 3.0, size - dot - 3.0))
}

pub(super) fn checkbox(checked: bool, size: f32, p: &Palette) -> El {
    el().size(size, size)
        .radius(size / 4.0)
        .center()
        .fill(if checked {
            p.accent
        } else {
            Color::TRANSPARENT
        })
        .border(1.0, if checked { p.accent } else { p.faint })
        .children(checked.then(|| icon(&icons::CHECK, size - 6.0).color(Color::WHITE)))
}

pub(super) fn switch<S: 'static>(
    key: &str,
    label: &str,
    on: bool,
    p: &Palette,
    toggle: impl Fn(&mut S) + 'static,
) -> El {
    el().key(key.to_owned())
        .size(40.0, 24.0)
        .radius(12.0)
        .fill(if on { p.accent } else { p.selected })
        .cursor(Cursor::Pointer)
        .role("switch")
        .label(label.to_owned())
        .checked(on)
        .focusable(true)
        .on_press(toggle)
        .child(
            el().size(18.0, 18.0)
                .radius(9.0)
                .fill(Color::WHITE)
                .absolute(if on { 19.0 } else { 3.0 }, 3.0),
        )
}

pub(super) fn spot(at: Spot) -> El {
    el().key(SPOT).size(1.0, 1.0).absolute(at.x, at.y)
}

pub(super) fn moment(at: &Moment, p: &Palette) -> El {
    text(at.label.as_str())
        .font(TIME)
        .color(p.faint)
        .help(at.full.as_str())
        .help_above()
}

pub(super) fn byline(author: &str, color: Option<u32>, at: &Moment, p: &Palette) -> El {
    let ink = color.and_then(super::discord_color).unwrap_or(p.heading);
    row()
        .gap(8.0)
        .center_y()
        .child(text(author.to_owned()).font(NAME).color(ink))
        .child(moment(at, p))
}

pub(super) fn popover(key: &str, p: &Palette) -> El {
    col()
        .key(key.to_owned())
        .radius(10.0)
        .fill(p.popover)
        .border(1.0, p.outline)
        .shadow(8.0, 24.0, p.shadow)
}

pub(super) fn at_spot(overlay: El, side: Side) -> El {
    overlay.anchored_fit(SPOT, side, Align::Start, 8.0)
}

pub(super) fn menu(key: &str, p: &Palette) -> El {
    popover(key, p).w(228.0).padding(6.0).gap(2.0).role("menu")
}

pub(super) fn menu_item(
    key: impl Into<String>,
    label: &str,
    glyph: Option<&'static Icon>,
    danger: bool,
    p: &Palette,
) -> El {
    let ink = if danger { p.danger_text } else { p.text };
    row()
        .key(key.into())
        .w_full()
        .h(32.0)
        .px(10.0)
        .gap(10.0)
        .center_y()
        .radius(6.0)
        .hover(p.selected)
        .cursor(Cursor::Pointer)
        .role("menuitem")
        .label(label.to_owned())
        .focusable(true)
        .child(glyph.map_or_else(
            || el().size(16.0, 16.0),
            |glyph| icon(glyph, 16.0).color(if danger { p.danger_text } else { p.muted }),
        ))
        .child(
            text(label.to_owned())
                .font(SMALL_STRONG)
                .color(ink)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
}

pub(super) fn menu_divider(p: &Palette) -> El {
    el().w_full()
        .h(7.0)
        .px(4.0)
        .center()
        .child(el().w_full().h(1.0).fill(p.separator))
}

pub(super) fn dialog(
    key: &str,
    label: &str,
    p: &Palette,
    close: impl Fn(&mut State) + Copy + 'static,
    card: El,
) -> El {
    col()
        .key(format!("{key}-overlay"))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .padding(24.0)
        .fill(p.scrim)
        .role("dialog")
        .label(label.to_owned())
        .modal(true, close)
        .on_background_press(close)
        .child(
            card.key(key.to_owned())
                .on_background_press(|_s: &mut State| {})
                .radius(12.0)
                .fill(p.card)
                .border(1.0, p.outline)
                .shadow(12.0, 40.0, p.shadow),
        )
}

pub(super) fn panel_header(
    title: &str,
    close_key: &str,
    close_label: &str,
    p: &Palette,
    close: impl Fn(&mut State) + 'static,
) -> El {
    row()
        .w_full()
        .h(48.0)
        .pl(16.0)
        .pr(8.0)
        .center_y()
        .justify_between()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.separator)
        .child(text(title.to_owned()).font(NAME).color(p.heading))
        .child(icon_button(close_key, close_label, &icons::CLOSE, 32.0, p).on_press(close))
}

pub(super) fn empty(glyph: &'static Icon, title: &str, detail: &str, p: &Palette) -> El {
    col()
        .w_full()
        .grow(1.0)
        .center()
        .padding(32.0)
        .gap(8.0)
        .child(
            el().size(64.0, 64.0)
                .radius(32.0)
                .center()
                .fill(p.card)
                .mb(8.0)
                .child(icon(glyph, 28.0).color(p.muted)),
        )
        .child(text(title.to_owned()).font(NAME).color(p.heading))
        .child(
            text(detail.to_owned())
                .font(BODY)
                .color(p.muted)
                .wrap()
                .max_w(380.0)
                .align(Align::Center),
        )
}

pub(super) fn list_failure(
    key: &str,
    message: &str,
    cached: bool,
    retry: fn(&mut State),
    p: &Palette,
) -> El {
    let notice = if cached {
        row().flex_wrap()
    } else {
        col().grow(1.0)
    };
    notice
        .w_full()
        .padding(12.0)
        .gap(12.0)
        .center()
        .child(text(message.to_owned()).font(NAME).color(p.heading).wrap())
        .child(
            button(key, "Try again", Tone::Secondary, p).on_press(move |s: &mut State| {
                s.dismiss_notice();
                retry(s);
            }),
        )
}

pub(super) fn spinner(size: f32, p: &Palette) -> El {
    icon(&icons::SPINNER, size)
        .color(p.muted)
        .role("progressbar")
        .label("Loading")
        .looping(rune::LoopSpec::rotation(1.0))
}

pub(super) const APP_WIDTH: f32 = 34.0;

pub(super) fn app_tag(p: &Palette) -> El {
    tag("APP", p.accent).w(APP_WIDTH).help("App")
}

pub(super) fn name_badges(
    bot: bool,
    devices: Option<El>,
    server: Option<&ServerTag>,
    images: &Images,
    p: &Palette,
) -> impl Iterator<Item = El> {
    [
        bot.then(|| app_tag(p)),
        devices,
        server.map(|tag| server_tag(tag, images, p)),
    ]
    .into_iter()
    .flatten()
}

pub(super) fn tag(label: &str, fill: Color) -> El {
    row().h(16.0).px(5.0).radius(4.0).center().fill(fill).child(
        text(label.to_owned())
            .font(crate::palette::BADGE)
            .color(Color::WHITE),
    )
}

pub(super) fn server_tag(tag: &ServerTag, images: &Images, p: &Palette) -> El {
    let badge = tag.badge.as_deref().and_then(|url| images.get(url));
    row()
        .h(16.0)
        .px(4.0)
        .gap(3.0)
        .radius(4.0)
        .center_y()
        .fill(p.selected)
        .role("img")
        .label(format!("Server tag {}", tag.text))
        .children(badge.map(|image| el().size(12.0, 12.0).pixels(image.pixels())))
        .child(
            text(tag.text.as_str())
                .font(crate::palette::BADGE)
                .color(p.text),
        )
}

pub(super) fn strong(value: &str, p: &Palette) -> El {
    text(value.to_owned()).font(BODY_STRONG).color(p.heading)
}

pub(super) fn note(value: &str, p: &Palette) -> El {
    text(value.to_owned()).font(SMALL).color(p.muted).wrap()
}

pub(super) fn open_url(url: &str, tx: &mut Tx) {
    if let Err(error) = tx.open_url(url) {
        tracing::warn!(%error, "could not open the link");
    }
}

const KNOB: f32 = 14.0;
const SLIDER: f32 = 200.0;
const STEP: u16 = 5;

fn nearest(fraction: f32, most: u16) -> u16 {
    let wanted = fraction * f32::from(most);
    (0..=most)
        .step_by(usize::from(STEP))
        .min_by(|a, b| {
            let distance = |value: u16| (f32::from(value) - wanted).abs();
            distance(*a).total_cmp(&distance(*b))
        })
        .unwrap_or_default()
}

pub(super) fn slider(
    key: String,
    label: &str,
    value: u16,
    most: u16,
    p: &Palette,
    change: impl Fn(&mut State, u16) + 'static,
) -> El {
    let share = f32::from(value.min(most)) / f32::from(most.max(1));
    let change = std::rc::Rc::new(change);
    let by_key = std::rc::Rc::clone(&change);
    row()
        .shrink()
        .min_w(0.0)
        .gap(12.0)
        .center_y()
        .child(
            el().key(key)
                .size(SLIDER, 24.0)
                .shrink()
                .min_w(0.0)
                .cursor(Cursor::Pointer)
                .role("slider")
                .label(label.to_owned())
                .focusable(true)
                .on_drag(move |s: &mut State, drag: &mut rune::Drag, _tx: &mut Tx| {
                    let travel = (drag.w - KNOB).max(1.0);
                    let fraction = (drag.x - KNOB / 2.0) / travel;
                    change(s, nearest(fraction.clamp(0.0, 1.0), most));
                })
                .a11y_value(format!("{value}%"))
                .on_step(move |s: &mut State, by, _tx: &mut Tx| {
                    by_key(
                        s,
                        if by < 0 {
                            value.saturating_sub(STEP)
                        } else {
                            value.saturating_add(STEP).min(most)
                        },
                    );
                })
                .child(el().h(4.0).radius(2.0).fill(p.selected).pin(
                    Some(0.0),
                    Some(10.0),
                    Some(0.0),
                    None,
                ))
                .child(
                    el().pin(Some(0.0), Some(0.0), Some(KNOB), Some(0.0)).child(
                        el().w_frac(share)
                            .h_full()
                            .child(el().h(4.0).radius(2.0).fill(p.accent).pin(
                                Some(0.0),
                                Some(10.0),
                                Some(-KNOB / 2.0),
                                None,
                            ))
                            .child(
                                el().size(KNOB, KNOB)
                                    .radius(KNOB / 2.0)
                                    .fill(Color::WHITE)
                                    .pin(None, Some((24.0 - KNOB) / 2.0), Some(-KNOB), None),
                            ),
                    ),
                ),
        )
        .child(
            text(format!("{value}%"))
                .font(SMALL)
                .color(p.muted)
                .w(40.0)
                .shrink_by(0.0),
        )
}

pub(super) fn talking_ring(picture: El, size: f32, on: bool, p: &Palette) -> El {
    let ring = (size / 14.0).max(2.0);
    let outer = size + 4.0 * ring;
    el().size(size, size).child(picture).child(
        el().size(outer, outer)
            .radius(outer / 2.0)
            .border(ring, if on { p.online } else { Color::TRANSPARENT })
            .absolute(-2.0 * ring, -2.0 * ring),
    )
}
