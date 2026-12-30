use rune::{El, ScrollSpec, Tx, col, icon, row, text};

use super::avatar;
use super::controls::{Tone, button, icon_button, note, tag, text_button};
use crate::icons;
use crate::palette::{BODY, HEADLINE, Palette, SMALL_STRONG, TITLE};
use crate::snapshot::{ChannelItem, ChannelView, VoiceUser};
use crate::state::stage::ROOM_FOR_BOTH;
use crate::state::video::Room;
use crate::state::{ClientScreen, Pressed, State};

pub(super) const FACE: f32 = 56.0;
const GLOW: [f32; 2] = [1_100.0, 900.0];
const NARROWEST_CHAT: f32 = 360.0;
const WIDEST_CHAT: f32 = 480.0;

pub(super) fn person(s: &State, room: Room, user: &VoiceUser, p: &Palette) -> El {
    let id = user.id;
    let image = user.avatar.as_deref().and_then(|url| s.images.get(url));
    let quiet = if user.deafened {
        Some(&icons::DEAFENED)
    } else {
        user.muted.then_some(&icons::MUTED)
    };
    let watch = (s.can_watch(room, user) && !s.is_watching(id)).then(|| {
        text_button(format!("watch-{id}"), "Watch stream", p)
            .label(format!("Watch {}'s stream", user.name))
            .on_press(move |s: &mut State| s.watch_stream(room.channel, id))
    });
    col()
        .key(format!("caller-{id}"))
        .w(112.0)
        .pt(10.0)
        .pb(8.0)
        .px(6.0)
        .gap(8.0)
        .items_center()
        .radius(10.0)
        .hover(p.hover)
        .cursor(rune::Cursor::Pointer)
        .role("button")
        .label(format!("Open {}'s profile", user.name))
        .focusable(true)
        .on_press(move |s: &mut State, tx: &mut Tx| s.open_profile(id, Pressed::of(tx)))
        .child(avatar(&user.initials, id.get(), FACE, image))
        .child(
            row()
                .w_full()
                .gap(4.0)
                .center()
                .child(
                    text(user.name.as_str())
                        .font(SMALL_STRONG)
                        .color(p.text)
                        .truncate()
                        .shrink()
                        .min_w(0.0),
                )
                .children(user.streaming.then(|| tag("LIVE", p.danger)))
                .children(quiet.map(|glyph| icon(glyph, 13.0).color(p.muted))),
        )
        .children(watch)
}

pub(super) fn who(people: &[VoiceUser]) -> String {
    match people {
        [] => "No one is currently in voice".to_owned(),
        [one] => format!("{} is currently in voice", one.name),
        [one, two] => format!("{} and {} are currently in voice", one.name, two.name),
        [one, two, three] => format!(
            "{}, {} and {} are currently in voice",
            one.name, two.name, three.name
        ),
        [one, two, rest @ ..] => format!(
            "{}, {} and {} others are currently in voice",
            one.name,
            two.name,
            rest.len()
        ),
    }
}

fn lobby(
    s: &State,
    client: &ClientScreen,
    channel: &ChannelView,
    item: &ChannelItem,
    p: &Palette,
) -> El {
    let id = channel.id;
    let faces = (!item.voice.is_empty()).then(|| {
        row()
            .key("callers")
            .max_w(620.0)
            .max_h(260.0)
            .mt(8.0)
            .gap(4.0)
            .justify_center()
            .flex_wrap()
            .scroll(ScrollSpec::default())
            .children(
                item.voice
                    .iter()
                    .map(|user| person(s, item.into(), user, p)),
            )
    });
    let join = if item.joinable {
        button("join-voice", "Join voice", Tone::Primary, p)
            .h(40.0)
            .px(20.0)
            .on_press(move |s: &mut State| s.join_voice(id))
    } else {
        note("You can't join this voice channel.", p)
    };
    col()
        .key("lobby")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .px(16.0)
        .center()
        .gap(8.0)
        .fill(p.rail)
        .radial_gradient(
            [0.5, 1.15],
            GLOW,
            [
                (0.0, p.accent.alpha(0.55)),
                (0.45, p.accent.alpha(0.22)),
                (1.0, p.accent.alpha(0.04)),
            ],
        )
        .child(
            text(channel.title.as_str())
                .font(HEADLINE)
                .color(p.heading)
                .wrap_anywhere(),
        )
        .child(
            text(who(&item.voice))
                .key("who-is-here")
                .font(BODY)
                .color(p.text)
                .wrap()
                .align(rune::Align::Center),
        )
        .children(faces)
        .child(join.mt(12.0))
        .child(super::stage::header(client, channel, true, p))
}

fn chat(s: &State, client: &ClientScreen, channel: &ChannelView, p: &Palette) -> El {
    let header = row()
        .key("chat-panel-header")
        .w_full()
        .h(48.0)
        .shrink_by(0.0)
        .pl(16.0)
        .pr(8.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.separator)
        .child(icon(&icons::CHAT, 20.0).color(p.muted))
        .child(
            text(channel.title.as_str())
                .font(TITLE)
                .color(p.heading)
                .truncate()
                .help_when_truncated(channel.title.clone())
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(
            icon_button("pins-button", "Pinned messages", &icons::PIN, 32.0, p)
                .on_press(|s: &mut State| s.toggle_pins()),
        )
        .child(
            icon_button("close-chat", "Close chat", &icons::CLOSE, 32.0, p)
                .on_press(|s: &mut State| s.toggle_chat()),
        );
    let panel = col()
        .key("chat-panel")
        .h_full()
        .min_h(0.0)
        .shrink_by(0.0)
        .fill(p.chat)
        .border_sides([0.0, 0.0, 0.0, 1.0], p.separator);
    match &client.snapshot.pins {
        Some(pinned) => panel
            .child(super::pins::view(pinned.as_deref(), client.online(), &s.images, p).w_full()),
        None => panel
            .child(header)
            .child(super::chat::beside_call(s, client, channel, p)),
    }
}

pub(super) fn view(
    s: &State,
    client: &ClientScreen,
    channel: &ChannelView,
    width: f32,
    p: &Palette,
) -> El {
    let narrow = width < ROOM_FOR_BOTH;
    let side = if let Some(found) = client.search() {
        Some(super::search::view(found, &s.images, p))
    } else {
        client
            .shows_voice_chat()
            .then(|| chat(s, client, channel, p))
            .map(|chat| chat.w((width * 0.4).clamp(NARROWEST_CHAT, WIDEST_CHAT)))
    };
    let body = row()
        .key("main-body")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .on_layout(|s: &mut State, [_, _, width, _]| s.measure_page(width));
    let side = match side {
        Some(side) if narrow => return body.child(side.w_full()),
        side => side,
    };
    let inside = s.call_here().is_some_and(|call| call.channel == channel.id);
    let call = s.scene().filter(|_| inside).map_or_else(
        || {
            let mut items = client.snapshot.channels.iter();
            items
                .find(|item| item.id == channel.id)
                .map(|item| lobby(s, client, channel, item, p))
        },
        |scene| Some(super::stage::view(s, client, channel, &scene, p)),
    );
    body.children(call).children(side)
}

#[cfg(test)]
mod tests;
