use discidium_video::{FrameRate, Quality, Resolution};
use rune::{Color, Cursor, El, SurfaceFit, col, el, icon, row, text};

use crate::icons;
use crate::palette::{Palette, SMALL_STRONG, TIME};
use crate::state::State;
use crate::state::broadcast::{Choice, Chooser};
use crate::view::controls::{checkbox, section};

pub(super) fn sources(list: &[Choice], p: &Palette) -> El {
    let mut groups = col().w_full().gap(16.0);
    for (screen, label) in [(true, "Screens"), (false, "Windows")] {
        let mut choices = list
            .iter()
            .enumerate()
            .filter(|(_, item)| item.screen == screen)
            .peekable();
        if choices.peek().is_none() {
            continue;
        }
        let tiles = choices.map(|(index, item)| source(index, item, p));
        groups = groups.child(
            col()
                .w_full()
                .gap(8.0)
                .child(section(label, p))
                .child(row().w_full().flex_wrap().gap(12.0).children(tiles)),
        );
    }
    groups
}

fn source(index: usize, item: &Choice, p: &Palette) -> El {
    let glyph = if item.screen {
        &icons::DESKTOP
    } else {
        &icons::PRESENT
    };
    let frame = el()
        .w_full()
        .h(86.0)
        .center()
        .clip_rounded(6.0)
        .fill(p.rail);
    let frame = match item.thumbnail() {
        Some(image) => frame
            .key(format!("capture-thumbnail-{index}"))
            .pixels_fit(image, SurfaceFit::Fit),
        None => frame.child(icon(glyph, 28.0).color(p.faint)),
    };
    col()
        .key(format!("capture-source-{index}"))
        .w(184.0)
        .padding(6.0)
        .gap(4.0)
        .radius(10.0)
        .fill(p.input)
        .border(1.0, p.outline)
        .hover(p.selected)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .role("button")
        .label(item.name.clone())
        .on_visible(move |s: &mut State, visible, tx| {
            if visible {
                s.preview_thumbnail(index);
            }
            tx.live_only();
        })
        .on_press(move |s: &mut State| s.select_source(index))
        .child(frame)
        .child(
            text(item.name.as_str())
                .w_full()
                .font(SMALL_STRONG)
                .color(p.heading)
                .truncate_middle()
                .help_when_truncated(item.name.clone()),
        )
        .children(item.detail.as_deref().map(|detail| {
            text(detail)
                .w_full()
                .font(TIME)
                .color(p.muted)
                .truncate()
                .help_when_truncated(detail.to_owned())
        }))
}

fn options<T: Copy + Eq + 'static>(
    label: &str,
    current: T,
    values: impl Iterator<Item = (T, &'static str, &'static str)>,
    set: impl Fn(&mut Quality, T) + Copy + 'static,
    p: &Palette,
) -> El {
    let buttons = values.map(|(value, name, hint)| {
        let selected = current == value;
        el().key(format!("capture-{name}"))
            .h(32.0)
            .grow(1.0)
            .center()
            .radius(6.0)
            .role("radio")
            .label(name)
            .help(hint)
            .checked(selected)
            .focusable(true)
            .cursor(Cursor::Pointer)
            .fill(if selected {
                p.accent
            } else {
                Color::TRANSPARENT
            })
            .hover(if selected { p.accent } else { p.hover })
            .child(text(name).font(SMALL_STRONG).color(if selected {
                Color::WHITE
            } else {
                p.text
            }))
            .on_press(move |s: &mut State| {
                if let Some(chooser) = &mut s.broadcast.chooser {
                    set(&mut chooser.quality, value);
                }
            })
    });
    col().w_full().gap(5.0).child(section(label, p)).child(
        row()
            .role("radiogroup")
            .label(label.to_owned())
            .w_full()
            .padding(3.0)
            .radius(8.0)
            .fill(p.sidebar)
            .children(buttons),
    )
}

pub(super) fn cursor(checked: bool, system_picker: bool, p: &Palette) -> El {
    row()
        .key("capture-cursor")
        .h(24.0)
        .gap(6.0)
        .center_y()
        .shrink_by(0.0)
        .role("checkbox")
        .checked(checked)
        .label("Show cursor")
        .focusable(true)
        .cursor(Cursor::Pointer)
        .help(if system_picker {
            "Changing this opens your desktop picker again."
        } else {
            "Include the mouse pointer in the stream."
        })
        .help_above()
        .child(
            text("Show cursor")
                .font(TIME)
                .color(p.muted)
                .group_color(p.heading),
        )
        .child(checkbox(checked, 16.0, p))
        .on_press(State::toggle_share_cursor)
}

pub(super) fn quality(chooser: &Chooser, p: &Palette) -> El {
    let resolutions = [
        (Resolution::P480, "480p", "Up to 854 × 480"),
        (Resolution::P720, "720p", "Up to 1280 × 720"),
        (Resolution::P1080, "1080p", "Up to 1920 × 1080"),
        (Resolution::P1440, "1440p", "Up to 2560 × 1440"),
        (
            Resolution::Source,
            "Source",
            "Original size up to 9.4 megapixels. Larger screens scale down.",
        ),
    ];
    let rates = [
        (FrameRate::Fps15, "15 FPS", "Up to 15 frames per second"),
        (FrameRate::Fps30, "30 FPS", "Up to 30 frames per second"),
        (
            FrameRate::Fps60,
            "60 FPS",
            "Up to 60 frames per second. High resolutions need more CPU.",
        ),
    ];
    col()
        .w_full()
        .gap(8.0)
        .child(options(
            "Resolution",
            chooser.quality.resolution,
            resolutions
                .into_iter()
                .filter(|(value, ..)| chooser.limits.resolution(*value)),
            |q, resolution| q.resolution = resolution,
            p,
        ))
        .child(options(
            "Frame rate",
            chooser.quality.frame_rate,
            rates
                .into_iter()
                .filter(|(value, ..)| value.fps() <= chooser.limits.max_fps()),
            |q, frame_rate| q.frame_rate = frame_rate,
            p,
        ))
}
