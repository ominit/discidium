use discidium_core::{Feed, Refusal, StreamStage};
use rune::native_surface::place::image_rect;
use rune::{
    Align, Color, Cursor, El, Icon, NativeSurface, ScrollSpec, SurfaceFit, SurfacePlace, Tx, col,
    el, icon, row, text,
};

use super::call::{chat_button, headphones, hung_up, microphone};
use super::controls::{Tone, bare_button, button, icon_button, slider, spinner, tag, text_button};
use super::{avatar, avatar_color};
use crate::icons;
use crate::images::darkened;
use crate::palette::{NAME, Palette, SMALL_STRONG, TITLE};
use crate::snapshot::{ChannelLook, ChannelView, VoiceUser};
use crate::state::stage::{AWAY, BOTTOM, GAP, Scene, Showing, Spotted, TOP, Tile};
use crate::state::{ClientScreen, Pressed, Spot, State};

const CORNER: f32 = 12.0;
const NARROW: f32 = 480.0;
const CHIP: f32 = 28.0;
const VIDEO_FIT: SurfaceFit = SurfaceFit::Fit;
const TOOL: f32 = 40.0;
const HEADER: f32 = 48.0;
const ROOM_FOR_WORDS: f32 = 120.0;
const FADED: f32 = 0.002;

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

fn face(s: &State, tile: &Tile, dim: bool) -> El {
    let picture = |url: &Option<String>| url.as_deref().and_then(|url| s.images.get(url));
    let image = picture(&tile.portrait).or_else(|| picture(&tile.avatar));
    let size = (tile.size.1 * 0.36).clamp(32.0, 80.0).round();
    avatar(&tile.initials, tile.user.get(), size, image)
        .key(key("face", tile.feed))
        .opacity(if dim { 0.5 } else { 1.0 })
}

const fn above_the_name(tile: &Tile) -> f32 {
    if tile.size.1 < ROOM_FOR_WORDS {
        CHIP + GAP
    } else {
        0.0
    }
}

fn stop_width(tile: &Tile) -> f32 {
    if tile.size.0 >= 224.0 { 96.0 } else { CHIP }
}

fn ringing(s: &State, tile: &Tile, p: &Palette) -> El {
    let user = tile.user;
    let channel = s.call_here().map(|call| call.channel);
    el().w_full()
        .h_full()
        .center()
        .child(face(s, tile, true))
        .children((tile.size.1 >= 200.0).then(|| {
            text("Ringing")
                .font(SMALL_STRONG)
                .color(Color::WHITE)
                .align(Align::Center)
                .pin(Some(0.0), Some(tile.size.1 / 2.0 + 48.0), Some(0.0), None)
        }))
        .children(channel.map(|channel| {
            let key = format!("stop-ringing-{user}");
            let label = format!("Stop ringing {}", tile.name);
            let stop = if stop_width(tile) == CHIP {
                icon_button(key, &label, &icons::BELL_OFF, CHIP, p)
            } else {
                text_button(key, "Stop ringing", p)
                    .label(label)
                    .w(stop_width(tile))
                    .h(CHIP)
                    .center()
                    .radius(8.0)
            };
            stop.fill(p.scrim)
                .pin(None, None, Some(GAP), Some(GAP))
                .on_press(move |s: &mut State| s.stop_ringing_person(channel, user))
        }))
}

fn offered(s: &State, tile: &Tile, p: &Palette) -> El {
    let user = tile.user;
    let channel = s.call_here().map(|call| call.channel);
    col()
        .center()
        .gap(10.0)
        .pb(above_the_name(tile))
        .children(
            (tile.size.1 >= ROOM_FOR_WORDS)
                .then(|| icon(&icons::DESKTOP, 28.0).color(Color::WHITE)),
        )
        .children(channel.map(|channel| {
            button(format!("watch-{user}"), "Watch stream", Tone::Secondary, p)
                .label(format!("Watch {}'s stream", tile.name))
                .on_press(move |s: &mut State| s.watch_stream(channel, user))
        }))
}

fn content(s: &State, tile: &Tile, picture: Option<&NativeSurface>, p: &Palette) -> El {
    let tint = tile
        .portrait
        .as_deref()
        .and_then(|url| s.images.tint(url))
        .unwrap_or_else(|| darkened(avatar_color(tile.user.get())));
    let still = || el().w_full().h_full().center().fill(tint);
    let screen = || {
        let frame = el().w_full().h_full().center().fill(Color::BLACK);
        match picture {
            Some(picture) => frame.native_surface(picture, VIDEO_FIT),
            None => frame,
        }
    };
    match tile.showing {
        Showing::Face => still().child(face(s, tile, false)),
        Showing::Ringing => still().child(ringing(s, tile, p)),
        Showing::Offered => still().child(offered(s, tile, p)),
        Showing::Playing => screen(),
        Showing::Loading => screen().children(s.call_screen.is_visible().then(|| spinner(24.0, p))),
        Showing::Paused => screen().child(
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

fn quiet(tile: &Tile) -> Option<(&'static Icon, &'static str)> {
    if tile.deafened {
        Some((&icons::DEAFENED, "deafened"))
    } else {
        tile.muted.then_some((&icons::MUTED, "muted"))
    }
}

fn picture_bounds(tile: &Tile, picture: Option<&NativeSurface>) -> [f32; 4] {
    let bounds = [0.0, 0.0, tile.size.0, tile.size.1];
    match picture.and_then(NativeSurface::latest_transfer_and_display_size) {
        Some((_, size)) => image_rect(bounds, size, VIDEO_FIT, SurfacePlace::CENTRED),
        None => bounds,
    }
}

fn caption(
    tile: &Tile,
    picture: Option<&NativeSurface>,
    awake: bool,
    full: bool,
    p: &Palette,
) -> El {
    let [x, y, width, height] = picture_bounds(tile, picture);
    let inset = |side: f32| ((side - CHIP) / 2.0).clamp(0.0, GAP);
    let left = x + inset(width);
    let bottom = tile.size.1 - y - height + inset(height);
    let max_width = if tile.showing == Showing::Ringing {
        tile.size.0 - stop_width(tile) - GAP * 3.0
    } else {
        (width - inset(width) * 2.0).min(tile.size.0 * 0.8)
    };
    let user = tile.user;
    let quiet = quiet(tile);
    let label = format!("Open {}'s profile", tile.name);
    row()
        .key(key("name", tile.feed))
        .h(CHIP.min(height))
        .px(8.0_f32.min(max_width / 4.0))
        .gap(6.0)
        .center_y()
        .radius(8.0)
        .clip_rounded(8.0)
        .fill(p.scrim)
        .max_w(max_width)
        .opacity(if awake || quiet.is_some() { 1.0 } else { 0.0 })
        .hover(p.selected)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label.clone())
        .help(label)
        .focusable(true)
        .on_press(move |s: &mut State, tx: &mut Tx| s.open_profile(user, Pressed::of(tx)))
        .children((tile.live && awake).then(|| {
            if max_width >= 60.0 {
                tag("LIVE", p.danger)
            } else {
                el().size(8.0, 8.0)
                    .radius(4.0)
                    .fill(p.danger)
                    .role("img")
                    .label("Live")
            }
        }))
        .children(quiet.map(|(glyph, state)| {
            icon(glyph, 15.0)
                .color(Color::WHITE)
                .role("img")
                .label(state)
        }))
        .children((awake || quiet.is_none()).then(|| {
            text(tile.name.as_str())
                .font(SMALL_STRONG)
                .color(Color::WHITE)
                .truncate()
                .shrink()
                .min_w(0.0)
        }))
        .pin(
            Some(left),
            None,
            None,
            Some(if full { bottom.max(BOTTOM) } else { bottom }),
        )
}

fn stream_volume(s: &State, tile: &Tile, p: &Palette) -> Option<El> {
    let Feed::Stream(owner) = tile.feed else {
        return None;
    };
    Some(
        slider(
            "stream-volume".to_owned(),
            "Stream volume",
            s.stream_volume(owner),
            200,
            p,
            move |s: &mut State, volume| s.set_stream_volume(owner, volume),
        )
        .key("stream-volume-line"),
    )
}

fn tools(s: &State, tile: &Tile, focused: bool, awake: bool, p: &Palette) -> El {
    let feed = tile.feed;
    let full = s.is_full_screen();
    let narrow = tile.size.0 < NARROW;
    let (label, glyph) = if full {
        ("Leave full screen", &icons::LEAVE_FULL_SCREEN)
    } else {
        ("Full screen", &icons::FULL_SCREEN)
    };
    let mut tools = row()
        .key(key("tools", feed))
        .padding(4.0)
        .gap(8.0)
        .center_y()
        .radius(10.0)
        .fill(p.popover)
        .opacity(if awake { 1.0 } else { 0.0 });
    if focused && matches!(feed, Feed::Stream(owner) if s.is_watching(owner)) {
        tools = tools
            .children((!narrow).then(|| icon(&icons::VOICE, 16.0).color(p.muted).ml(8.0)))
            .children(stream_volume(s, tile, p))
            .child(
                button(
                    "stop-watching",
                    if narrow { "Stop" } else { "Stop watching" },
                    Tone::Secondary,
                    p,
                )
                .label("Stop watching")
                .on_press(|s: &mut State| s.stop_watching()),
            );
    }
    tools
        .children((!full).then(|| {
            icon_button(key("full-screen", feed), label, glyph, 30.0, p)
                .on_press(move |s: &mut State| s.fill_screen_with(feed))
        }))
        .pin(None, Some(if full { HEADER } else { GAP }), Some(GAP), None)
}

fn described(tile: &Tile, focused: bool, talking: bool) -> String {
    let mut words = if tile.showing.is_video() {
        title(tile)
    } else {
        tile.name.clone()
    };
    if talking {
        words.push_str(", talking");
    } else if let Some((_, state)) = quiet(tile) {
        words = format!("{words}, {state}");
    }
    let size = if focused { "smaller" } else { "larger" };
    format!("{words}, show {size}")
}

fn card(s: &State, tile: &Tile, focused: bool, p: &Palette) -> El {
    let feed = tile.feed;
    let user = tile.user;
    let awake = s.call_screen.is_awake();
    let full = s.is_full_screen() && focused;
    let talking = matches!(feed, Feed::Camera(_)) && s.voice.talking.contains(&user);
    let (width, height) = tile.size;
    let corner = if full { 0.0 } else { CORNER };
    let picture = if tile.showing.is_video() {
        s.picture(feed)
    } else {
        None
    };
    let mut card = el()
        .key(key("tile", feed))
        .size(width, height)
        .shrink_by(0.0)
        .clip_rounded(corner)
        .radius(corner)
        .child(content(s, tile, picture.as_ref(), p));
    if tile.showing.is_video() {
        card = card
            .on_layout_tx(move |s: &mut State, [_, _, width, height], tx: &mut Tx| {
                s.measure_tile(feed, width, height);
                tx.live_only();
                tx.request_poll();
            })
            .on_visible(move |s: &mut State, visible, tx: &mut Tx| {
                s.scroll_tile(feed, visible);
                tx.request_poll();
            });
    }
    card = match tile.showing {
        Showing::Over(_) => return card.role("group").label(title(tile)),
        Showing::Ringing | Showing::Offered => card.role("group").label(tile.name.clone()),
        Showing::Face | Showing::Loading | Showing::Playing | Showing::Paused => card
            .role("button")
            .label(described(tile, focused, talking))
            .cursor(Cursor::Pointer)
            .focusable(true)
            .on_press(move |s: &mut State| s.focus_tile(feed))
            .on_secondary_press(move |s: &mut State, press, _tx: &mut Tx| {
                s.open_member_menu(user, Spot::from(press));
            }),
    };
    let focused_picture = picture.as_ref().filter(|_| focused);
    card.children(talking.then(|| {
        el().key(format!("talking-{user}"))
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .radius(corner)
            .border(3.0, p.online)
            .inert()
    }))
    .child(caption(tile, focused_picture, awake, full, p))
    .children(
        tile.showing
            .is_video()
            .then(|| tools(s, tile, focused, awake, p)),
    )
}

fn gallery(s: &State, scene: &Scene, p: &Palette) -> El {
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
            .children(scene.tiles.iter().map(|tile| card(s, tile, false, p)))
    });
    let empty = scene.focused.is_none() && scene.tiles.is_empty();
    col()
        .key("gallery")
        .w_full()
        .shrink()
        .min_h(0.0)
        .gap(GAP)
        .items_center()
        .children(scene.focused.as_ref().map(|tile| card(s, tile, true, p)))
        .children(strip)
        .children((empty && s.call_screen.is_visible()).then(|| spinner(28.0, p)))
}

fn away(s: &State, user: &VoiceUser, awake: bool, p: &Palette) -> El {
    let id = user.id;
    let image = user.avatar.as_deref().and_then(|url| s.images.get(url));
    let channel = s.call_here().map(|call| call.channel);
    row()
        .key(format!("absent-{id}"))
        .h(36.0)
        .max_w(280.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .opacity(if awake { 1.0 } else { 0.0 })
        .child(avatar(&user.initials, id.get(), 24.0, image).opacity(0.5))
        .child(
            text(user.name.as_str())
                .font(SMALL_STRONG)
                .color(p.muted)
                .truncate()
                .help_when_truncated(user.name.clone())
                .shrink()
                .min_w(0.0),
        )
        .children(channel.map(|channel| {
            text_button(format!("ring-{id}"), "Ring", p)
                .label(format!("Ring {}", user.name))
                .on_press(move |s: &mut State| s.ring_person(channel, id))
        }))
}

fn everyone_away(s: &State, scene: &Scene, awake: bool, p: &Palette) -> Option<El> {
    (!scene.away.is_empty()).then(|| {
        row()
            .key("away")
            .w_full()
            .h(AWAY)
            .shrink_by(0.0)
            .justify_center()
            .items_center()
            .flex_wrap()
            .scroll(ScrollSpec::default())
            .children(scene.away.iter().map(|user| away(s, user, awake, p)))
    })
}

pub(super) fn header(client: &ClientScreen, channel: &ChannelView, chat: bool, p: &Palette) -> El {
    let item = client
        .snapshot
        .channels
        .iter()
        .find(|item| item.id == channel.id);
    let unread = item.is_some_and(|item| item.unread);
    let mentions = item.map_or(0, |item| item.mentions);
    row()
        .key("stage-header")
        .h(HEADER)
        .pl(16.0)
        .pr(10.0)
        .gap(8.0)
        .center_y()
        .child(icon(super::sidebar::channel_icon(channel.look), 20.0).color(p.muted))
        .child(
            text(channel.title.as_str())
                .key("channel-title")
                .font(TITLE)
                .color(p.heading)
                .truncate()
                .help_when_truncated(channel.title.clone())
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .children(chat.then(|| chat_button(client.shows_voice_chat(), unread, mentions, p)))
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
}

fn invite(client: &ClientScreen, channel: &ChannelView, p: &Palette) -> Option<El> {
    let id = channel.id;
    let guild = {
        let cache = client.session.cache();
        cache
            .channel(id)
            .filter(|channel| cache.can_invite_to(channel))
            .and_then(|channel| channel.guild_id)
    }?;
    Some(
        icon_button("stage-invite", "Invite people", &icons::ADD_PERSON, TOOL, p)
            .on_press(move |s: &mut State| s.invite_people(guild, Some(id))),
    )
}

fn controls(s: &State, client: &ClientScreen, channel: &ChannelView, p: &Palette) -> El {
    let (label, glyph) = if s.is_full_screen() {
        ("Leave full screen", &icons::LEAVE_FULL_SCREEN)
    } else {
        ("Full screen", &icons::FULL_SCREEN)
    };
    let side = || row().grow(1.0).center_y();
    let spacing = if s.broadcast.active(crate::state::broadcast::Kind::Screen) {
        4.0
    } else {
        8.0
    };
    row()
        .key("stage-controls")
        .h(BOTTOM)
        .px(spacing)
        .gap(spacing)
        .center_y()
        .child(
            side()
                .gap(6.0)
                .children(invite(client, channel, p))
                .children(
                    s.is_full_screen()
                        .then(|| super::voice_panel::talk_label(s))
                        .flatten()
                        .map(|label| {
                            super::voice_panel::talk_button(s, &label, false, p)
                                .w(126.0)
                                .h(TOOL)
                                .help(label)
                        }),
                ),
        )
        .child(
            row()
                .padding(4.0)
                .gap(4.0)
                .center_y()
                .radius(12.0)
                .fill(p.rail)
                .border(1.0, p.outline)
                .child(microphone(s, Spotted::Stage, TOOL, p))
                .child(headphones(s, Spotted::Stage, TOOL, p))
                .children(super::broadcast::buttons(s, true, false, p)),
        )
        .child(
            bare_button("stage-leave", "Leave the call", TOOL, p)
                .on_press(|s: &mut State| s.leave_voice())
                .size(60.0, 48.0)
                .radius(12.0)
                .fill(p.danger)
                .child(hung_up(24.0, Color::WHITE)),
        )
        .child(
            side().justify_end().child(
                icon_button("stage-full-screen", label, glyph, TOOL, p)
                    .on_press(|s: &mut State| s.toggle_full_screen()),
            ),
        )
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
}

pub(super) fn view(
    s: &State,
    client: &ClientScreen,
    channel: &ChannelView,
    scene: &Scene,
    p: &Palette,
) -> El {
    let awake = s.call_screen.is_awake();
    let full = s.is_full_screen();
    let shown = if awake { 1.0 } else { FADED };
    let whole = full && scene.focused.is_some();
    let mut stage = col()
        .key("stage")
        .w_full()
        .fill(Color::BLACK)
        .center()
        .on_focus_within_change(|s: &mut State, inside, tx: &mut Tx| {
            s.keyboard_on_stage(inside, tx);
        })
        .on_pointer_move_local(|s: &mut State, _point, tx: &mut Tx| s.stir(tx))
        .on_hover_change(|s: &mut State, inside, tx: &mut Tx| {
            if inside {
                s.stir(tx);
            } else {
                s.pointer_left_stage(tx);
            }
        });
    stage = match scene.height {
        Some(height) => stage.h(height).shrink_by(0.0).pt(GAP),
        None => stage
            .h_full()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .min_h(0.0)
            .pt(if whole { 0.0 } else { TOP })
            .on_layout(|s: &mut State, [_, _, width, height]| s.measure_room(width, height)),
    };
    let names = scene.height.is_none().then(|| {
        let chat = channel.look == ChannelLook::Voice && !full;
        header(client, channel, chat, p)
            .gradient(p.scrim, Color::TRANSPARENT)
            .opacity(shown)
    });
    stage
        .pb(if whole { 0.0 } else { BOTTOM })
        .px(if whole { 0.0 } else { GAP })
        .child(gallery(s, scene, p))
        .children(everyone_away(s, scene, awake, p))
        .children(names)
        .child(
            controls(s, client, channel, p)
                .gradient(Color::TRANSPARENT, p.scrim)
                .opacity(shown),
        )
        .children((!awake).then(|| {
            el().key("wake-stage")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .a11y_hidden()
                .focusable(false)
                .on_press(|s: &mut State, tx: &mut Tx| s.stir(tx))
        }))
}

pub(super) fn full_screen(s: &State, client: &ClientScreen, p: &Palette) -> Option<El> {
    if !s.is_full_screen() || client.settings.is_some() {
        return None;
    }
    let channel = client.snapshot.channel.as_ref()?;
    let scene = s.scene()?;
    Some(
        col()
            .key("full-screen")
            .w_full()
            .h_full()
            .children(super::chat::notices(client, p))
            .child(view(s, client, channel, &scene, p)),
    )
}
