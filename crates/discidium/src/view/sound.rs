use rune::{Align, Color, Cursor, Drag, El, Side, Tx, col, el, icon, row, text};

use super::controls::{icon_button, popover, slider, spinner};
use crate::format::length;
use crate::icons;
use crate::palette::{BODY, Palette, SMALL_STRONG, TIME};
use crate::snapshot::{AttachmentItem, SoundItem};
use crate::state::State;
use crate::state::listening::{Listening, Playable};

const BARS: u16 = 40;
const BAR: f32 = 3.0;
const BAR_GAP: f32 = 2.0;
const TALLEST: f32 = 28.0;
const WAVE: f32 = 40.0 * (BAR + BAR_GAP);
const LINE: f32 = 220.0;
const STEP: f64 = 5.0;

pub(super) fn bars(levels: &[u8], count: usize) -> Vec<u8> {
    (0..count)
        .map(|index| {
            let edge = |index: usize| index * levels.len() / count.max(1);
            let end = edge(index + 1).max(edge(index) + 1);
            let part = levels.get(edge(index)..end.min(levels.len()));
            part.into_iter().flatten().max().copied().unwrap_or(0)
        })
        .collect()
}

pub(super) fn bar(level: u8, tallest: f32, ink: Color) -> El {
    let height = (f32::from(level) / 255.0 * tallest).max(BAR);
    el().size(BAR, height).radius(BAR / 2.0).fill(ink)
}

fn track(
    key: String,
    what: &Playable,
    width: f32,
    (at, total): (f64, Option<f64>),
    child: El,
) -> El {
    let seek = el()
        .key(key)
        .size(width, TALLEST)
        .role("slider")
        .label("Position")
        .a11y_value(length(at))
        .child(child);
    let Some(total) = total else {
        return seek;
    };
    let (dragged, stepped) = (what.clone(), what.clone());
    seek.cursor(Cursor::Pointer)
        .focusable(true)
        .on_drag(move |s: &mut State, drag: &mut Drag, _tx: &mut Tx| {
            let share = f64::from((drag.x / width).clamp(0.0, 1.0));
            s.seek_sound(&dragged, share * total);
        })
        .on_step(move |s: &mut State, by, _tx: &mut Tx| {
            let to = if by < 0 { at - STEP } else { at + STEP };
            s.seek_sound(&stepped, to.clamp(0.0, total));
        })
}

fn wave(sound: &SoundItem, share: f32, p: &Palette) -> El {
    let bars = bars(&sound.levels, usize::from(BARS));
    row()
        .size(WAVE, TALLEST)
        .gap(BAR_GAP)
        .center_y()
        .children((0u16..).zip(bars).map(|(index, level)| {
            let heard = f32::from(index) < share * f32::from(BARS);
            bar(level, TALLEST, if heard { p.link } else { p.faint })
        }))
}

fn line(share: f32, p: &Palette) -> El {
    let stripe = |width: f32, ink: Color| {
        el().size(width, 4.0)
            .radius(2.0)
            .fill(ink)
            .absolute(0.0, TALLEST / 2.0 - 2.0)
    };
    el().size(LINE, TALLEST)
        .child(stripe(LINE, p.selected))
        .child(stripe(LINE * share, p.accent))
}

fn play_button(key: &str, now: Option<&Listening>, what: &Playable, p: &Palette) -> El {
    let playing = now.is_some_and(|now| now.playing);
    let label = if playing { "Pause" } else { "Play" };
    let what = what.clone();
    el().key(format!("play-{key}"))
        .size(36.0, 36.0)
        .radius(18.0)
        .center()
        .fill(p.accent)
        .hover(p.hover)
        .press(p.selected)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label)
        .help(label)
        .focusable(true)
        .on_press(move |s: &mut State| s.toggle_playing(what.clone()))
        .child(if now.is_some_and(Listening::is_loading) {
            spinner(18.0, p)
        } else {
            let glyph = if playing { &icons::PAUSE } else { &icons::PLAY };
            icon(glyph, 18.0).color(Color::WHITE)
        })
}

fn speed_button(key: &str, speed: u16, p: &Palette) -> El {
    let shown = match speed {
        150 => "1.5x",
        200 => "2x",
        _ => "1x",
    };
    row()
        .key(format!("speed-{key}"))
        .h(24.0)
        .w(38.0)
        .center()
        .radius(12.0)
        .fill(p.selected)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(format!("Speed {shown}"))
        .help("Playback speed")
        .focusable(true)
        .on_press(|s: &mut State| s.cycle_speed())
        .child(text(shown).font(SMALL_STRONG).color(p.text))
}

fn volume_button(key: &str, what: &Playable, volume: u16, p: &Palette) -> El {
    let glyph = if volume == 0 {
        &icons::VOLUME_OFF
    } else {
        &icons::VOICE
    };
    let of = (what.message, what.index);
    icon_button(format!("volume-{key}"), "Volume", glyph, 30.0, p)
        .on_press(move |s: &mut State| s.show_file_volume(Some(of)))
}

fn save_button(key: &str, what: &Playable, p: &Palette) -> El {
    let (url, name) = (what.url.clone(), what.name.clone());
    icon_button(format!("save-{key}"), "Download", &icons::DOWNLOAD, 30.0, p)
        .on_press(move |s: &mut State, tx: &mut Tx| s.save_as(url.clone(), name.clone(), tx))
}

pub(super) fn volume_menu(s: &State, p: &Palette) -> Option<El> {
    let (message, index) = s.listening.volume_open?;
    let volume = s.settings.voice.file_volume;
    Some(
        popover("file-volume", p)
            .px(14.0)
            .py(8.0)
            .role("dialog")
            .label("Volume")
            .modal(true, |s: &mut State| s.show_file_volume(None))
            .child(slider(
                "file-volume-slider".to_owned(),
                "Volume",
                volume,
                100,
                p,
                State::set_file_volume,
            ))
            .anchored(
                format!("volume-{message}-{index}"),
                Side::Top,
                Align::Center,
                8.0,
            ),
    )
}

fn short(seconds: f64) -> f32 {
    std::time::Duration::try_from_secs_f64(seconds)
        .unwrap_or_default()
        .as_secs_f32()
}

pub(super) fn player(
    what: &Playable,
    item: &AttachmentItem,
    sound: &SoundItem,
    (now, speed, volume): (Option<&Listening>, u16, u16),
    p: &Palette,
) -> El {
    let key = format!("{}-{}", what.message, what.index);
    let now = now.filter(|now| now.is(what.message, what.index));
    let known = sound
        .length_ms
        .map(|ms| std::time::Duration::from_millis(ms).as_secs_f64());
    let total = now.and_then(|now| now.length).or(known).map(f64::ceil);
    let at = now.map_or(0.0, |now| now.at);
    let share = total.map_or(0.0, |total| {
        (short(at) / short(total).max(0.1)).clamp(0.0, 1.0)
    });
    let clock = match (now, total) {
        (Some(_), Some(total)) => format!("{} / {}", length(at), length(total)),
        (None, Some(total)) => length(total),
        (Some(_), None) => length(at),
        (None, None) => String::new(),
    };
    let is_wave = sound.voice && !sound.levels.is_empty();
    let (width, picture) = if is_wave {
        (WAVE, wave(sound, share, p))
    } else {
        (LINE, line(share, p))
    };
    let controls = row()
        .gap(12.0)
        .center_y()
        .child(play_button(&key, now, what, p))
        .child(track(
            format!("position-{key}"),
            what,
            width,
            (at, total),
            picture,
        ))
        .child(
            text(clock)
                .key(format!("clock-{key}"))
                .font(TIME)
                .color(p.muted)
                .min_w(32.0),
        )
        .child(speed_button(&key, speed, p))
        .child(
            row()
                .child(volume_button(&key, what, volume, p))
                .child(save_button(&key, what, p)),
        );
    let mut card = col()
        .key(format!("sound-{key}"))
        .shrink()
        .min_w(0.0)
        .gap(8.0)
        .py(8.0)
        .pl(10.0)
        .pr(12.0)
        .radius(if sound.voice { 26.0 } else { 10.0 })
        .fill(p.card)
        .border(1.0, p.separator);
    if !sound.voice {
        card = card.w(470.0);
        card = card.child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    text(item.name.as_str())
                        .font(BODY)
                        .color(p.heading)
                        .truncate_middle()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                )
                .child(text(item.size.as_str()).font(TIME).color(p.faint)),
        );
    }
    row().child(
        card.child(controls)
            .children(now.and_then(|now| now.problem.as_deref()).map(|problem| {
                text(format!("Couldn't play this: {problem}"))
                    .key(format!("sound-problem-{key}"))
                    .font(TIME)
                    .color(p.danger_text)
                    .wrap_anywhere()
            })),
    )
}

#[cfg(test)]
mod tests;
