use rune::{Cursor, El, Tx, col, icon, row, text};

use super::super::{artwork, controls::open_url};
use crate::format::stopwatch;
use crate::icons;
use crate::images::Images;
use crate::palette::{DETAIL_STRONG, Palette, SMALL, TICKING};
use crate::snapshot::{Doing, Playing, ProfileView};
use crate::state::{State, unix_ms};

const ART: f32 = 60.0;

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
        .cursor(Cursor::Pointer)
        .role("link")
        .label(format!("Open {song} on Spotify"))
        .focusable(true)
        .on_press(move |_s: &mut State, tx: &mut Tx| open_url(&link, tx))
}

fn time(playing: &Playing, p: &Palette) -> Option<El> {
    let since = playing.since_ms?;
    let now = unix_ms();
    Some(match playing.until_ms {
        Some(until) => artwork::progress("activity", since, until, now, p, std::convert::identity),
        None => text(format!("{} elapsed", stopwatch(since, now)))
            .key("activity-elapsed")
            .font(TICKING)
            .color(p.muted),
    })
}

pub(super) fn list(
    profile: &ProfileView,
    images: &Images,
    p: &Palette,
) -> impl Iterator<Item = El> {
    let first = profile.playing.first();
    profile
        .playing
        .iter()
        .enumerate()
        .filter(move |(index, playing)| !profile.own || *index == 0 || Some(*playing) != first)
        .map(move |(index, playing)| view(index, playing, images, p))
}

fn view(index: usize, playing: &Playing, images: &Images, p: &Palette) -> El {
    let named_above = !matches!(playing.doing, Doing::Playing | Doing::Competing);
    let mut lines = [playing.detail.as_deref(), playing.state.as_deref()]
        .into_iter()
        .flatten();
    let title = if named_above {
        lines.next().unwrap_or(&playing.name)
    } else {
        &playing.name
    };
    let name = text(title)
        .truncate()
        .font(DETAIL_STRONG)
        .color(p.heading)
        .shrink()
        .min_w(0.0);
    let words = col()
        .key("activity-words")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(row().w_full().child(opens(
            row().shrink().min_w(0.0).child(name),
            "activity-title",
            title,
            playing,
        )))
        .children(
            lines
                .chain(playing.album.as_deref())
                .enumerate()
                .map(|(slot, line)| {
                    text(line)
                        .key(format!("activity-line-{slot}"))
                        .truncate()
                        .font(SMALL)
                        .color(p.text)
                }),
        )
        .children(
            time(playing, p).map(|time| row().key("activity-time").w_full().pt(3.0).child(time)),
        );
    let art = (playing.image.is_some() || playing.game_icon.is_some()).then(|| {
        opens(
            row().child(artwork::cover(playing, images, ART, p)),
            "activity-art",
            title,
            playing,
        )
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
                        .truncate()
                        .font(SMALL)
                        .color(p.text)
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
