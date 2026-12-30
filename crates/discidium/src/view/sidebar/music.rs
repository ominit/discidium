use std::time::Duration;

use discidium_plugin::music::{Command, Controls, Repeat};
use rune::{Cursor, Drag, El, Phase, Tx, col, icon, row, text};

use crate::music::Target;

use crate::icons;
use crate::palette::{DETAIL_STRONG, Palette, TIME};
use crate::state::{State, unix_ms};
use crate::view::artwork;
use crate::view::controls::{bare_button, open_url};

const PLAYER: &str = "music-player";

pub(super) fn view(s: &State, p: &Palette) -> Option<El> {
    let song = s.music.track.as_ref()?;
    let title = song.detail.as_deref()?;
    let artist = song.state.as_deref().unwrap_or_default();
    let mut panel = col()
        .key(PLAYER)
        .role("group")
        .label("Music player")
        .w_full()
        .px(12.0)
        .py(10.0)
        .gap(6.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], p.separator)
        .on_hover_change(|s: &mut State, inside, tx: &mut Tx| {
            s.music.hovered = inside || (tx.focus_visible() && tx.focus_within(PLAYER));
        })
        .on_focus_within_change(|s: &mut State, focused, tx: &mut Tx| {
            s.music.hovered = (focused && tx.focus_visible()) || tx.is_hovered(PLAYER);
        });
    let mut name = text(title)
        .key("music-title")
        .font(DETAIL_STRONG)
        .color(p.heading)
        .truncate();
    if let Some(url) = song.track.clone() {
        name = row()
            .shrink()
            .min_w(0.0)
            .child(name.group_color(p.link))
            .key("music-open")
            .hover_group()
            .cursor(Cursor::Pointer)
            .role("link")
            .label(format!("Open {title} on {}", song.name))
            .focusable(true)
            .on_press(move |_: &mut State, tx: &mut Tx| open_url(&url, tx));
    }
    let details = [
        ("music-artist", artist),
        ("music-album", song.album.as_deref().unwrap_or_default()),
    ];
    let line = row()
        .key("music-track")
        .w_full()
        .gap(10.0)
        .center_y()
        .child(artwork::cover(song, &s.images, 44.0, p))
        .child(
            col().grow(1.0).shrink().min_w(0.0).child(name).children(
                details
                    .into_iter()
                    .filter(|(_, value)| !value.is_empty())
                    .map(|(key, value)| text(value).key(key).font(TIME).color(p.text).truncate()),
            ),
        );
    panel = panel.child(line);
    let provider = s.music.controls(&s.plugins);
    if let (Some(start), Some(end)) = (song.since_ms, song.until_ms)
        && start < end
    {
        let now = unix_ms();
        panel = panel.child(artwork::progress("music", start, end, now, p, |bar| {
            if let Some((target, Controls { seek: true, .. })) = provider {
                seek(bar, target, now.saturating_sub(start), end - start)
            } else {
                bar
            }
        }));
    }
    if let Some((target, controls)) = provider {
        if song.track.is_none() {
            panel = panel.focusable(true);
        }
        if s.music.hovered {
            panel = panel.children(transport(target, controls, p));
        }
    }
    Some(panel)
}

fn seek(bar: El, target: Target, elapsed: u64, total: u64) -> El {
    let last = total.saturating_sub(1);
    row()
        .key("music-seek")
        .role("slider")
        .label("Track position")
        .a11y_value(format!("{} of {} seconds", elapsed / 1000, total / 1000))
        .cursor(Cursor::Pointer)
        .focusable(true)
        .grow(1.0)
        .h(20.0)
        .center_y()
        .child(bar)
        .on_drag(move |s: &mut State, drag: &mut Drag, _: &mut Tx| {
            if drag.phase == Phase::Up && !drag.cancelled() {
                let fraction = (drag.x / drag.w.max(1.0)).clamp(0.0, 1.0);
                let ms = Duration::from_millis(total)
                    .mul_f64(f64::from(fraction))
                    .as_millis();
                target.send(
                    s,
                    Command::Seek(u64::try_from(ms).unwrap_or(last).min(last)),
                );
            }
        })
        .on_step(move |s: &mut State, by, _: &mut Tx| {
            let ms = if by < 0 {
                elapsed.saturating_sub(5000)
            } else {
                elapsed.saturating_add(5000)
            };
            target.send(s, Command::Seek(ms.min(last)));
        })
}

fn transport(target: Target, controls: Controls, p: &Palette) -> Option<El> {
    let skips = controls.previous || controls.next;
    let actions = [
        controls.shuffle.map(|on| {
            (
                "music-shuffle",
                "Shuffle",
                &icons::SHUFFLE,
                Command::Shuffle(!on),
                on,
            )
        }),
        skips.then_some((
            "music-previous",
            "Previous track",
            &icons::PREVIOUS,
            Command::Previous,
            false,
        )),
        controls.playing.map(|playing| {
            if playing {
                (
                    "music-pause",
                    "Pause",
                    &icons::MUSIC_PAUSE,
                    Command::Pause,
                    false,
                )
            } else {
                (
                    "music-play",
                    "Play",
                    &icons::MUSIC_PLAY,
                    Command::Play,
                    false,
                )
            }
        }),
        skips.then_some((
            "music-next",
            "Next track",
            &icons::NEXT,
            Command::Next,
            false,
        )),
        controls.repeat.map(|mode| {
            let (label, glyph, next) = match mode {
                Repeat::Off => ("Repeat all", &icons::REPEAT, Repeat::All),
                Repeat::All => ("Repeat one", &icons::REPEAT, Repeat::One),
                Repeat::One => ("Turn off repeat", &icons::REPEAT_ONE, Repeat::Off),
            };
            (
                "music-repeat",
                label,
                glyph,
                Command::Repeat(next),
                mode != Repeat::Off,
            )
        }),
    ];
    let mut buttons = actions.into_iter().flatten().peekable();
    buttons.peek()?;
    Some(
        row()
            .key("music-controls")
            .w_full()
            .center()
            .gap(7.0)
            .children(buttons.map(|(key, label, glyph, command, active)| {
                let (size, ink, enabled) = match command {
                    Command::Previous => (24.0, p.text, controls.previous),
                    Command::Next => (24.0, p.text, controls.next),
                    Command::Play | Command::Pause => (24.0, p.heading, true),
                    Command::Shuffle(_) | Command::Repeat(_) | Command::Seek(_) => {
                        (21.0, p.muted, true)
                    }
                };
                let mut button = bare_button(key, label, 36.0, p).radius(10.0).help_above();
                if matches!(command, Command::Shuffle(_)) {
                    button = button.role("switch").checked(active);
                }
                let ink = if active {
                    button = button.fill(p.online.alpha(0.14));
                    p.online_text
                } else {
                    ink
                };
                button
                    .disabled(!enabled)
                    .opacity(if enabled { 1.0 } else { 0.35 })
                    .on_press(move |s: &mut State| target.send(s, command))
                    .child(icon(glyph, size).color(ink).group_color(p.heading))
            })),
    )
}
