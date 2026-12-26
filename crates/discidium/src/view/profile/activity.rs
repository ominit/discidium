use rune::{Cursor, El, SurfaceFit, Tx, col, el, icon, row, text};

use super::super::controls::open_url;
use crate::format::{call_time, stopwatch};
use crate::icons;
use crate::images::Images;
use crate::palette::{DETAIL_STRONG, Palette, SMALL, TICKING};
use crate::snapshot::{Doing, Playing};
use crate::state::{State, unix_ms};

const ART: f32 = 60.0;
const BAR: f32 = 3.0;

fn heading(playing: &Playing) -> String {
    match playing.doing {
        Doing::Playing => "Playing".to_owned(),
        Doing::Streaming => format!("Streaming on {}", playing.name),
        Doing::Listening => format!("Listening to {}", playing.name),
        Doing::Watching => format!("Watching {}", playing.name),
        Doing::Competing => "Competing in".to_owned(),
    }
}

fn opens(part: El, key: &str, song: &str, playing: &Playing) -> El {
    let Some(link) = playing.track.clone() else {
        return part;
    };
    part.key(key.to_owned())
        .hover_group()
        .cursor(Cursor::Pointer)
        .role("link")
        .label(format!("Open {song} on Spotify"))
        .focusable(true)
        .on_press(move |_s: &mut State, tx: &mut Tx| open_url(&link, tx))
}

fn progress(since: u64, until: u64, now: u64, p: &Palette) -> El {
    let length = until.saturating_sub(since);
    let played = now.saturating_sub(since).min(length);
    let part = |ms: u64| std::time::Duration::from_millis(ms).as_secs_f32();
    let share = if length == 0 {
        1.0
    } else {
        part(played) / part(length)
    };
    let time = |ms: u64| text(call_time(ms / 1000)).font(TICKING).color(p.text);
    row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(time(played).key("activity-played"))
        .child(
            row()
                .key("activity-progress")
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .h(BAR)
                .radius(BAR / 2.0)
                .fill(p.selected)
                .role("progressbar")
                .label("Played")
                .a11y_value(format!(
                    "{} of {}",
                    call_time(played / 1000),
                    call_time(length / 1000)
                ))
                .child(
                    el().w(0.0)
                        .grow(share)
                        .h(BAR)
                        .radius(BAR / 2.0)
                        .fill(p.heading),
                )
                .child(el().w(0.0).grow(1.0 - share).h(BAR)),
        )
        .child(time(length).key("activity-length"))
}

fn time(playing: &Playing, p: &Palette) -> Option<El> {
    let since = playing.since_ms?;
    let now = unix_ms();
    Some(match playing.until_ms {
        Some(until) => progress(since, until, now, p),
        None => text(format!("{} elapsed", stopwatch(since, now)))
            .key("activity-elapsed")
            .font(TICKING)
            .color(p.muted),
    })
}

pub(super) fn view(index: usize, playing: &Playing, images: &Images, p: &Palette) -> El {
    let named_above = !matches!(playing.doing, Doing::Playing | Doing::Competing);
    let mut lines = [playing.detail.as_deref(), playing.state.as_deref()]
        .into_iter()
        .flatten();
    let title = if named_above {
        lines.next().unwrap_or(&playing.name)
    } else {
        &playing.name
    };
    let mut name = text(title.to_owned())
        .font(DETAIL_STRONG)
        .color(p.heading)
        .truncate()
        .shrink()
        .min_w(0.0);
    if playing.track.is_some() {
        name = name.group_color(p.link);
    }
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(row().w_full().child(opens(
            row().shrink().min_w(0.0).child(name),
            "activity-title",
            title,
            playing,
        )))
        .children(lines.map(|line| text(line.to_owned()).font(SMALL).color(p.text).truncate()))
        .children(time(playing, p).map(|time| row().w_full().pt(3.0).child(time)));
    let art = playing
        .image
        .as_deref()
        .and_then(|url| images.get(url))
        .map(|image| {
            let art = el()
                .size(ART, ART)
                .radius(8.0)
                .pixels_fit(image.pixels(), SurfaceFit::Fill);
            opens(art, "activity-art", title, playing)
        });
    col()
        .key(format!("activity-{index}"))
        .w_full()
        .padding(8.0)
        .gap(8.0)
        .radius(8.0)
        .fill(p.hover)
        .on_visible(move |s: &mut State, on_screen, tx: &mut Tx| {
            s.activity_on_screen(index, on_screen, tx);
        })
        .child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(
                    text(heading(playing))
                        .font(SMALL)
                        .color(p.text)
                        .truncate()
                        .shrink()
                        .min_w(0.0),
                )
                .children(
                    playing
                        .on_spotify
                        .then(|| icon(&icons::SPOTIFY, 12.0).color(p.muted)),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(10.0)
                .center_y()
                .children(art)
                .child(words),
        )
}
