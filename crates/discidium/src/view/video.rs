use discidium_core::{Feed, Refusal, StreamStage};
use rune::{Align, Color, Cursor, El, ScrollSpec, SurfaceFit, Tx, col, el, icon, row, text};

use super::controls::{Tone, button, icon_button, slider, spinner, tag};
use crate::icons;
use crate::palette::{NAME, Palette, SMALL_STRONG};
use crate::state::video::{GAP, Scene, Showing, Tile};
use crate::state::{Spot, State};

const CORNER: f32 = 10.0;
const NARROW: f32 = 420.0;

fn title(tile: &Tile) -> String {
    match tile.feed {
        Feed::Camera(_) => format!("{}'s camera", tile.name),
        Feed::Stream(_) => format!("{}'s stream", tile.name),
    }
}

fn key(prefix: &str, feed: Feed) -> String {
    match feed {
        Feed::Camera(user) => format!("{prefix}-camera-{user}"),
        Feed::Stream(user) => format!("{prefix}-stream-{user}"),
    }
}

fn ending(stage: StreamStage, name: &str) -> String {
    match stage {
        StreamStage::Refused(Refusal::Full) => "This stream is full.".to_owned(),
        StreamStage::Refused(Refusal::NotAllowed) => {
            "You don't have permission to watch this stream.".to_owned()
        }
        StreamStage::Refused(Refusal::ServerLimit) => {
            "This server has too many streams right now.".to_owned()
        }
        StreamStage::Refused(Refusal::WrongPlace) => {
            "This stream isn't in your voice channel.".to_owned()
        }
        StreamStage::Refused(Refusal::NoAnswer) => {
            "Discord didn't answer. Try again in a moment.".to_owned()
        }
        StreamStage::Refused(Refusal::Other) => {
            "Discord didn't let you watch this stream.".to_owned()
        }
        StreamStage::Lost => "The connection to the stream was lost.".to_owned(),
        StreamStage::Ended
        | StreamStage::Asking
        | StreamStage::Connecting
        | StreamStage::Live
        | StreamStage::Paused => format!("{name} stopped streaming."),
    }
}

fn message(words: String) -> El {
    text(words)
        .font(NAME)
        .color(Color::WHITE)
        .wrap()
        .max_w(360.0)
        .align(Align::Center)
}

fn over(s: &State, tile: &Tile, stage: StreamStage, p: &Palette) -> El {
    let mut buttons = row().gap(8.0);
    let again = stage != StreamStage::Ended;
    if let (true, Some(stream)) = (again, s.watched()) {
        let (channel, owner) = (stream.channel, stream.owner);
        buttons = buttons.child(
            button("watch-again", "Try again", Tone::Primary, p)
                .on_press(move |s: &mut State| s.watch_stream(channel, owner)),
        );
    }
    col()
        .key("stream-over")
        .role("status")
        .center()
        .gap(12.0)
        .padding(12.0)
        .child(message(ending(stage, &tile.name)))
        .child(
            buttons.child(
                button("close-stream", "Close", Tone::Secondary, p)
                    .on_press(|s: &mut State| s.stop_watching()),
            ),
        )
}

fn screen(s: &State, tile: &Tile, p: &Palette) -> El {
    let frame = el().w_full().h_full().center().fill(Color::BLACK);
    let picture = s.picture(tile.feed);
    let filled = match &picture {
        Some(picture) => frame.native_surface(picture, SurfaceFit::Fit),
        None => frame,
    };
    match tile.showing {
        Showing::Playing => filled,
        Showing::Loading => filled.child(spinner(24.0, p)),
        Showing::Paused => filled.child(
            row()
                .key(key("paused", tile.feed))
                .role("status")
                .h(32.0)
                .px(12.0)
                .gap(8.0)
                .center_y()
                .radius(16.0)
                .fill(p.scrim)
                .child(icon(&icons::PAUSE, 16.0).color(Color::WHITE))
                .child(text("Paused").font(SMALL_STRONG).color(Color::WHITE)),
        ),
        Showing::Over(stage) => el()
            .w_full()
            .h_full()
            .center()
            .fill(Color::BLACK)
            .child(over(s, tile, stage, p)),
    }
}

fn caption(tile: &Tile, p: &Palette) -> El {
    let (Feed::Camera(user) | Feed::Stream(user)) = tile.feed;
    let label = format!("Open {}'s profile", tile.name);
    let mut caption = row()
        .key(key("name", tile.feed))
        .h(24.0)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .radius(6.0)
        .fill(p.scrim)
        .max_w_frac(0.8)
        .hover(p.selected)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label.clone())
        .help(label)
        .focusable(true)
        .on_press(move |s: &mut State, tx: &mut Tx| s.open_profile(user, Spot::of(tx)));
    if matches!(tile.feed, Feed::Stream(_)) {
        caption = caption.child(tag("LIVE", p.danger));
    }
    let quiet = if tile.deafened {
        Some(&icons::DEAFENED)
    } else {
        tile.muted.then_some(&icons::MUTED)
    };
    caption
        .child(
            text(tile.name.as_str())
                .font(SMALL_STRONG)
                .color(Color::WHITE)
                .truncate()
                .shrink()
                .min_w(0.0),
        )
        .children(quiet.map(|glyph| icon(glyph, 13.0).color(Color::WHITE)))
        .pin(Some(8.0), None, None, Some(8.0))
}

fn card(s: &State, tile: &Tile, focused: bool, p: &Palette) -> El {
    let feed = tile.feed;
    let name = title(tile);
    let ended = matches!(tile.showing, Showing::Over(_));
    let mut card = el()
        .key(key("tile", feed))
        .clip_rounded(CORNER)
        .hover_group()
        .on_layout_tx(move |s: &mut State, [_, _, width, height], tx: &mut Tx| {
            s.measure_tile(feed, width, height);
            tx.live_only();
            tx.request_poll();
        })
        .on_visible(move |s: &mut State, visible, tx: &mut Tx| {
            s.scroll_tile(feed, visible);
            tx.request_poll();
        })
        .child(screen(s, tile, p));
    if let Feed::Camera(user) = feed
        && s.voice.talking.contains(&user)
    {
        card = card.border(2.0, p.online);
    }
    if ended {
        return card.role("group").label(name);
    }
    card = card
        .role("button")
        .label(if focused {
            format!("Show {name} smaller")
        } else {
            format!("Show {name} larger")
        })
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .on_press(move |s: &mut State| s.focus_tile(feed))
        .child(caption(tile, p));
    card.child(
        icon_button(
            key("full-screen", feed),
            "Full screen",
            &icons::FULL_SCREEN,
            30.0,
            p,
        )
        .fill(p.popover)
        .group_opacity(0.0, 1.0)
        .pin(None, Some(8.0), Some(8.0), None)
        .on_press(move |s: &mut State| s.toggle_full_screen(feed)),
    )
}

fn stream_controls(s: &State, tile: &Tile, p: &Palette) -> Option<El> {
    let Feed::Stream(owner) = tile.feed else {
        return None;
    };
    if matches!(tile.showing, Showing::Over(_)) {
        return None;
    }
    let narrow = tile.size.0 < NARROW;
    let stop = if narrow { "Stop" } else { "Stop watching" };
    Some(
        row()
            .key("stream-controls")
            .h(36.0)
            .gap(16.0)
            .center()
            .children((!narrow).then(|| icon(&icons::VOICE, 16.0).color(p.muted)))
            .child(slider(
                "stream-volume".to_owned(),
                "Stream volume",
                s.stream_volume(owner),
                200,
                p,
                move |s: &mut State, volume| s.set_stream_volume(owner, volume),
            ))
            .child(
                button("stop-watching", stop, Tone::Secondary, p)
                    .label("Stop watching")
                    .on_press(|s: &mut State| s.stop_watching()),
            ),
    )
}

pub(super) fn gallery(s: &State, scene: &Scene, p: &Palette) -> El {
    let strip = (!scene.tiles.is_empty()).then(|| {
        row()
            .key("tiles")
            .w_full()
            .shrink()
            .min_h(0.0)
            .gap(GAP)
            .justify_center()
            .flex_wrap()
            .scroll(ScrollSpec::default())
            .children(scene.tiles.iter().map(|tile| {
                let (width, height) = tile.size;
                card(s, tile, false, p).size(width, height)
            }))
    });
    let mut gallery = col().key("gallery").w_full().gap(GAP).items_center();
    if let Some(tile) = &scene.focused {
        gallery = gallery
            .child(
                card(s, tile, true, p)
                    .w_full()
                    .h(tile.size.1)
                    .shrink_by(0.0),
            )
            .children(stream_controls(s, tile, p));
    }
    gallery.shrink().min_h(0.0).children(strip)
}

pub(super) fn full_screen(s: &State, tile: &Tile, p: &Palette) -> El {
    let feed = tile.feed;
    let mut bar = row()
        .key("full-screen-bar")
        .px(12.0)
        .py(8.0)
        .gap(8.0)
        .center_y()
        .radius(12.0)
        .fill(p.popover)
        .group_opacity(0.0, 1.0)
        .child(super::call::microphone(s, 36.0, p).key("full-screen-microphone"))
        .child(super::call::headphones(s, 36.0, p).key("full-screen-headphones"));
    if let Feed::Stream(owner) = feed {
        bar = bar
            .child(icon(&icons::VOICE, 16.0).color(p.muted))
            .child(slider(
                "full-screen-volume".to_owned(),
                "Stream volume",
                s.stream_volume(owner),
                200,
                p,
                move |s: &mut State, volume| s.set_stream_volume(owner, volume),
            ));
    }
    let leave = icon_button(
        "leave-full-screen",
        "Leave full screen",
        &icons::LEAVE_FULL_SCREEN,
        36.0,
        p,
    )
    .on_press(move |s: &mut State| s.toggle_full_screen(feed));
    el().key("full-screen")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(Color::BLACK)
        .role("dialog")
        .label(title(tile))
        .modal(true, move |s: &mut State| s.toggle_full_screen(feed))
        .on_layout_tx(move |s: &mut State, [_, _, width, height], tx: &mut Tx| {
            s.measure_tile(feed, width, height);
            tx.live_only();
            tx.request_poll();
        })
        .child(screen(s, tile, p))
        .child(
            row()
                .hover_group()
                .h(120.0)
                .center()
                .pin(Some(0.0), None, Some(0.0), Some(0.0))
                .child(bar.child(leave)),
        )
}

pub(super) fn strip(s: &State, p: &Palette) -> Option<El> {
    let stream = s.watched().filter(|stream| !stream.stage.is_over())?;
    let (client, _) = s.call()?;
    let name = client.session.cache().user(stream.owner).map_or_else(
        || "a stream".to_owned(),
        |user| user.display_name().to_owned(),
    );
    Some(
        row()
            .key("watching-strip")
            .w_full()
            .h(32.0)
            .pl(6.0)
            .gap(6.0)
            .center_y()
            .child(icon(&icons::DESKTOP, 14.0).color(p.muted))
            .child(
                text(format!("Watching {name}"))
                    .font(SMALL_STRONG)
                    .color(p.text)
                    .truncate()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            )
            .child(
                icon_button(
                    "strip-stop-watching",
                    "Stop watching",
                    &icons::CLOSE,
                    28.0,
                    p,
                )
                .on_press(|s: &mut State| s.stop_watching()),
            ),
    )
}
