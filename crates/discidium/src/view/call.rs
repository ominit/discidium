use discidium_core::Feed;
use discidium_core::voice::Status;
use rune::{Color, Cursor, El, ScrollSpec, Tx, col, icon, row, text};

use super::avatar;
use super::controls::{Tone, button, icon_button, note, tag, talking_ring, text_button};
use crate::icons;
use crate::palette::{NAME, Palette, SMALL_STRONG, TIME};
use crate::snapshot::{ChannelItem, ChannelLook, ChannelView, VoiceUser};
use crate::state::video::{Room, STAGE_SHARE, Scene};
use crate::state::{ClientScreen, Spot, State};

pub(super) const FACE: f32 = 64.0;

const fn described(status: Status) -> &'static str {
    match status {
        Status::Connecting => "Connecting",
        Status::Authenticating => "Checking in",
        Status::OpeningMedia => "Opening the line",
        Status::Connected => "Voice connected",
        Status::Reconnecting => "Reconnecting",
    }
}

pub(super) fn microphone(s: &State, size: f32, p: &Palette) -> El {
    let voice = &s.settings.voice;
    let off = voice.muted || voice.deafened;
    let (label, glyph) = if off {
        ("Unmute", &icons::MUTED)
    } else {
        ("Mute", &icons::MICROPHONE)
    };
    switchable("toggle-microphone", label, glyph, off, size, p)
        .on_press(|s: &mut State| s.toggle_microphone())
}

pub(super) fn headphones(s: &State, size: f32, p: &Palette) -> El {
    let off = s.settings.voice.deafened;
    let (label, glyph) = if off {
        ("Undeafen", &icons::DEAFENED)
    } else {
        ("Deafen", &icons::HEADPHONES)
    };
    switchable("toggle-headphones", label, glyph, off, size, p)
        .on_press(|s: &mut State| s.toggle_deafen())
}

fn switchable(
    key: &str,
    label: &str,
    glyph: &'static rune::Icon,
    off: bool,
    size: f32,
    p: &Palette,
) -> El {
    icon_button(key, label, glyph, size, p)
        .role("switch")
        .checked(!off)
        .fill(if off {
            p.danger.alpha(0.25)
        } else {
            Color::TRANSPARENT
        })
}

fn hang_up(key: &str, size: f32, p: &Palette) -> El {
    icon_button(key, "Leave the call", &icons::HANG_UP, size, p)
        .on_press(|s: &mut State| s.leave_voice())
}

pub(super) fn strip(s: &State, p: &Palette) -> Option<El> {
    let (client, call) = s.call()?;
    let connected = call.status == Status::Connected;
    let ink = if connected { p.online } else { p.idle };
    let place = client.session.cache().voice_place(call.channel);
    let quality = match (&call.ping_ms, &call.privacy_code) {
        (Some(ping), Some(_)) => format!("{ping} ms, end-to-end encrypted"),
        (Some(ping), None) => format!("{ping} ms"),
        (None, _) => described(call.status).to_owned(),
    };
    let here = s.call_here().is_some();
    let channel = call.channel;
    let mut details = col()
        .key("call-place")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .px(6.0)
        .py(4.0)
        .radius(8.0)
        .child(
            row()
                .gap(6.0)
                .center_y()
                .help(quality)
                .child(icon(&icons::SIGNAL, 14.0).color(ink))
                .child(
                    text(described(call.status))
                        .key("call-status")
                        .font(SMALL_STRONG)
                        .color(ink)
                        .truncate(),
                ),
        )
        .child(
            text(place.clone())
                .font(TIME)
                .color(p.muted)
                .truncate()
                .help_when_truncated(place.clone()),
        );
    if here {
        details = details
            .hover(p.hover)
            .cursor(Cursor::Pointer)
            .role("button")
            .label(format!("Open {place}"))
            .focusable(true)
            .on_press(move |s: &mut State| s.reveal_channel(channel));
    }
    let mut card = col()
        .key("call-strip")
        .w_full()
        .padding(4.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], p.separator)
        .child(
            row()
                .w_full()
                .h(44.0)
                .gap(2.0)
                .center_y()
                .child(details)
                .child(hang_up("leave-call", 32.0, p)),
        )
        .children(super::video::strip(s, p));
    if let Some(problem) = &s.voice.problem {
        card = card.child(
            row()
                .w_full()
                .px(6.0)
                .pb(6.0)
                .gap(6.0)
                .role("alert")
                .child(icon(&icons::ALERT, 14.0).color(p.danger_text))
                .child(
                    text(problem.as_str())
                        .font(TIME)
                        .color(p.danger_text)
                        .wrap_anywhere()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                ),
        );
    }
    Some(card)
}

fn watch_link(s: &State, room: Room, user: &VoiceUser, p: &Palette) -> Option<El> {
    let (place, id) = (room.channel, user.id);
    (s.can_watch(room, user) && !s.is_watching(id)).then(|| {
        text_button(format!("watch-{id}"), "Watch stream", p)
            .on_press(move |s: &mut State| s.watch_stream(place, id))
    })
}

pub(super) fn person(s: &State, room: Room, user: &VoiceUser, p: &Palette) -> El {
    let id = user.id;
    let image = user.avatar.as_deref().and_then(|url| s.images.get(url));
    let talking = s.voice.talking.contains(&id);
    let mut name = row().w_full().gap(4.0).center().child(
        text(user.name.as_str())
            .font(SMALL_STRONG)
            .color(if talking { p.heading } else { p.muted })
            .truncate()
            .shrink()
            .min_w(0.0),
    );
    if user.streaming {
        name = name.child(tag("LIVE", p.danger));
    }
    if user.deafened {
        name = name.child(icon(&icons::DEAFENED, 13.0).color(p.faint));
    } else if user.muted {
        name = name.child(icon(&icons::MUTED, 13.0).color(p.faint));
    }
    col()
        .key(format!("caller-{id}"))
        .w(112.0)
        .pt(12.0)
        .pb(6.0)
        .px(6.0)
        .gap(12.0)
        .center()
        .radius(10.0)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(if talking {
            format!("{}, talking", user.name)
        } else {
            user.name.clone()
        })
        .focusable(true)
        .on_press(move |s: &mut State, tx: &mut Tx| s.open_profile(id, Spot::of(tx)))
        .child(talking_ring(
            avatar(&user.initials, id.get(), FACE, image),
            FACE,
            talking,
            p,
        ))
        .child(name)
        .children(watch_link(s, room, user, p))
}

fn chip(s: &State, room: Room, user: &VoiceUser, p: &Palette) -> El {
    let id = user.id;
    let image = user.avatar.as_deref().and_then(|url| s.images.get(url));
    let talking = s.voice.talking.contains(&id);
    let quiet = if user.deafened {
        Some(&icons::DEAFENED)
    } else {
        user.muted.then_some(&icons::MUTED)
    };
    row()
        .key(format!("caller-{id}"))
        .h(36.0)
        .max_w(280.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .radius(8.0)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(if talking {
            format!("{}, talking", user.name)
        } else {
            user.name.clone()
        })
        .focusable(true)
        .on_press(move |s: &mut State, tx: &mut Tx| s.open_profile(id, Spot::of(tx)))
        .child(talking_ring(
            avatar(&user.initials, id.get(), 24.0, image),
            24.0,
            talking,
            p,
        ))
        .child(
            text(user.name.as_str())
                .font(SMALL_STRONG)
                .color(if talking { p.heading } else { p.muted })
                .truncate()
                .shrink()
                .min_w(0.0),
        )
        .children(user.streaming.then(|| tag("LIVE", p.danger)))
        .children(quiet.map(|glyph| icon(glyph, 13.0).color(p.faint)))
        .children(watch_link(s, room, user, p))
}

pub(super) fn chips(s: &State, scene: &Scene, room: Room, people: &[VoiceUser], p: &Palette) -> El {
    let on_camera = |user: &VoiceUser| {
        let mut tiles = scene.focused.iter().chain(&scene.tiles);
        tiles.any(|tile| tile.feed == Feed::Camera(user.id))
    };
    row()
        .key("chips")
        .w_full()
        .max_h(scene.chips)
        .shrink_by(0.0)
        .gap(4.0)
        .justify_center()
        .flex_wrap()
        .scroll(ScrollSpec::default())
        .children(
            people
                .iter()
                .filter(|user| !on_camera(user))
                .map(|user| chip(s, room, user, p)),
        )
}

fn room<'a>(client: &'a ClientScreen, channel: &ChannelView) -> Option<&'a ChannelItem> {
    client
        .snapshot
        .channels
        .iter()
        .find(|item| item.id == channel.id)
}

pub(super) fn stage(
    s: &State,
    client: &ClientScreen,
    channel: &ChannelView,
    p: &Palette,
) -> Option<El> {
    if matches!(channel.look, ChannelLook::Person | ChannelLook::Group) {
        return super::private_call::stage(s, client, channel, p);
    }
    if channel.look != ChannelLook::Voice {
        return None;
    }
    let item = room(client, channel)?;
    let id = channel.id;
    let inside = s.call_here().is_some_and(|call| call.channel == id);
    let scene = s.scene().filter(|_| inside);
    let room = Room {
        channel: id,
        open: item.joinable,
    };
    let people = if let Some(scene) = &scene {
        chips(s, scene, room, &item.voice, p)
    } else if item.voice.is_empty() {
        col()
            .key("nobody-here")
            .h(96.0)
            .center()
            .gap(4.0)
            .child(text("Nobody's here yet").font(NAME).color(p.heading))
            .child(note("Join and people in the server will see you're in.", p))
    } else {
        row()
            .key("callers")
            .w_full()
            .max_h(280.0)
            .gap(4.0)
            .center()
            .flex_wrap()
            .scroll(ScrollSpec::default())
            .children(item.voice.iter().map(|user| person(s, room, user, p)))
    };
    let controls = if inside {
        row()
            .gap(8.0)
            .center_y()
            .child(microphone(s, 40.0, p).key("stage-microphone"))
            .child(headphones(s, 40.0, p).key("stage-headphones"))
            .child(
                button("stage-leave", "Leave", Tone::Danger, p)
                    .on_press(|s: &mut State| s.leave_voice()),
            )
    } else if item.joinable {
        row().child(
            button("join-voice", "Join voice", Tone::Primary, p)
                .on_press(move |s: &mut State| s.join_voice(id)),
        )
    } else {
        row().child(note("You can't join this voice channel.", p))
    };
    Some(platform(s, scene.as_ref(), people, controls, p))
}

pub(super) fn platform(
    s: &State,
    scene: Option<&Scene>,
    people: El,
    controls: El,
    p: &Palette,
) -> El {
    col()
        .key("stage")
        .w_full()
        .max_h_frac(STAGE_SHARE)
        .shrink()
        .px(16.0)
        .py(16.0)
        .gap(14.0)
        .center()
        .fill(p.rail)
        .border_sides([0.0, 0.0, 1.0, 0.0], p.separator)
        .children(scene.map(|scene| super::video::gallery(s, scene, p)))
        .child(people)
        .child(controls.key("stage-controls"))
}
