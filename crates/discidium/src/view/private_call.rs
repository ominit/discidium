use discidium_core::model::{ChannelId, MessageId, UserId};
use rune::{El, ScrollSpec, col, row, text};

use super::avatar;
use super::call::{FACE, chips, headphones, microphone, person, platform};
use super::controls::{Face, Tone, button, face, icon_button, note, popover, text_button};
use crate::icons;
use crate::palette::{NAME, Palette, SMALL, SMALL_STRONG};
use crate::snapshot::{CallAction, CallView, ChannelView, VoiceUser};
use crate::state::calls::Incoming;
use crate::state::video::Room;
use crate::state::{ClientScreen, State};

fn absent(
    s: &State,
    user: &VoiceUser,
    ringing: bool,
    inside: Option<ChannelId>,
    p: &Palette,
) -> El {
    let id = user.id;
    let image = user.avatar.as_deref().and_then(|url| s.images.get(url));
    let action = inside.map(|channel| ring_button(channel, id, &user.name, ringing, p));
    col()
        .key(format!("absent-{id}"))
        .w(112.0)
        .pt(12.0)
        .pb(6.0)
        .px(6.0)
        .gap(6.0)
        .center()
        .child(
            avatar(&user.initials, id.get(), FACE, image).opacity(if ringing { 0.7 } else { 0.35 }),
        )
        .child(
            text(user.name.as_str())
                .font(SMALL_STRONG)
                .color(p.muted)
                .truncate()
                .mt(6.0),
        )
        .children(ringing.then(|| text("Ringing").font(SMALL).color(p.faint)))
        .children(action)
}

fn absent_chip(s: &State, user: &VoiceUser, ringing: bool, channel: ChannelId, p: &Palette) -> El {
    let id = user.id;
    let image = user.avatar.as_deref().and_then(|url| s.images.get(url));
    row()
        .key(format!("absent-{id}"))
        .h(36.0)
        .max_w(280.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .child(
            avatar(&user.initials, id.get(), 24.0, image).opacity(if ringing { 0.7 } else { 0.35 }),
        )
        .child(
            text(user.name.as_str())
                .font(SMALL_STRONG)
                .color(p.faint)
                .truncate()
                .shrink()
                .min_w(0.0),
        )
        .child(ring_button(channel, id, &user.name, ringing, p))
}

fn ring_button(channel: ChannelId, user: UserId, name: &str, ringing: bool, p: &Palette) -> El {
    if ringing {
        text_button(format!("stop-ringing-{user}"), "Stop ringing", p)
            .label(format!("Stop ringing {name}"))
            .on_press(move |s: &mut State| s.stop_ringing_person(channel, user))
    } else {
        text_button(format!("ring-{user}"), "Ring", p)
            .label(format!("Ring {name}"))
            .on_press(move |s: &mut State| s.ring_person(channel, user))
    }
}

pub(super) fn stage(
    s: &State,
    client: &ClientScreen,
    channel: &ChannelView,
    p: &Palette,
) -> Option<El> {
    let id = channel.id;
    let inside = s.call_here().is_some_and(|call| call.channel == id);
    let joining = CallView::default();
    let call = match (&channel.call, inside) {
        (Some(call), _) => call,
        (None, true) => &joining,
        (None, false) => return None,
    };
    let session = client.session.id();
    let ringer = inside.then_some(id);
    let room = Room {
        channel: id,
        open: true,
    };
    let scene = s.scene().filter(|_| inside);
    let ringing = call.ringing.iter().map(|user| (user, true));
    let away = call.away.iter().map(|user| (user, false));
    let people = if let Some(scene) = &scene {
        chips(s, scene, room, &call.people, p).children(
            ringing
                .chain(away)
                .map(|(user, ringing)| absent_chip(s, user, ringing, id, p)),
        )
    } else {
        row()
            .key("callers")
            .w_full()
            .max_h(280.0)
            .gap(4.0)
            .justify_center()
            .items_start()
            .flex_wrap()
            .scroll(ScrollSpec::default())
            .children(call.people.iter().map(|user| person(s, room, user, p)))
            .children(
                ringing
                    .chain(away.filter(|_| inside))
                    .map(|(user, ringing)| absent(s, user, ringing, ringer, p)),
            )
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
    } else if call.unavailable {
        row().child(note(
            "Discord is having trouble with this call. It should come back on its own.",
            p,
        ))
    } else if call.ringing_me {
        row()
            .gap(8.0)
            .center_y()
            .child(
                button("stage-decline", "Decline", Tone::Danger, p)
                    .on_press(move |s: &mut State| s.decline_call(session, id)),
            )
            .child(
                button("stage-accept", "Accept", Tone::Primary, p)
                    .on_press(move |s: &mut State| s.accept_call(session, id)),
            )
    } else {
        row().child(
            button("join-call", "Join call", Tone::Primary, p)
                .on_press(move |s: &mut State| s.start_call(id)),
        )
    };
    Some(platform(s, scene.as_ref(), people, controls, p))
}

pub(super) fn header_button(
    s: &State,
    client: &ClientScreen,
    channel: &ChannelView,
    p: &Palette,
) -> Option<El> {
    let id = channel.id;
    let inside = s.call_here().is_some_and(|call| call.channel == id);
    if inside || !channel.callable || !client.session.capabilities().calls {
        return None;
    }
    let label = if s.is_calling(id) {
        "Calling"
    } else if channel.call.is_some() {
        "Join the call"
    } else {
        "Start a call"
    };
    Some(
        icon_button("start-call", label, &icons::PHONE, 32.0, p)
            .on_press(move |s: &mut State| s.start_call(id)),
    )
}

pub(super) fn message_action(
    message: MessageId,
    channel: ChannelId,
    action: CallAction,
    p: &Palette,
) -> El {
    let label = match action {
        CallAction::Join => "Join call",
        CallAction::CallBack => "Call back",
    };
    text_button(format!("call-action-{message}"), label, p)
        .mt(1.0)
        .on_press(move |s: &mut State| s.start_call(channel))
}

fn card(s: &State, call: &Incoming, p: &Palette) -> El {
    let (session, channel) = (call.session, call.channel);
    let title = call.title();
    let (seed, image) = call
        .caller
        .as_ref()
        .map_or((channel.get(), None), |caller| {
            let image = caller.avatar.as_deref().and_then(|url| s.images.get(url));
            (caller.id.get(), image)
        });
    popover(&format!("incoming-{channel}"), p)
        .w(280.0)
        .padding(14.0)
        .gap(12.0)
        .role("alertdialog")
        .label(format!("{title}, {}", call.detail()))
        .child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(face(
                    &Face {
                        initials: &crate::format::initials(title),
                        seed,
                        image,
                        status: None,
                    },
                    44.0,
                    p.popover,
                    p,
                ))
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(title.to_owned())
                                .font(NAME)
                                .color(p.heading)
                                .truncate(),
                        )
                        .child(text(call.detail()).font(SMALL).color(p.muted).truncate()),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(
                    button(format!("decline-{channel}"), "Decline", Tone::Danger, p)
                        .grow(1.0)
                        .on_press(move |s: &mut State| s.decline_call(session, channel)),
                )
                .child(
                    button(format!("accept-{channel}"), "Accept", Tone::Primary, p)
                        .grow(1.0)
                        .on_press(move |s: &mut State| s.accept_call(session, channel)),
                ),
        )
}

pub(super) fn incoming(s: &State, p: &Palette) -> Option<El> {
    let cards: Vec<El> = s
        .incoming_elsewhere()
        .map(|call| card(s, call, p))
        .collect();
    (!cards.is_empty()).then(|| {
        col()
            .key("incoming-calls")
            .gap(8.0)
            .pin(
                None,
                Some(super::title_bar::HEIGHT + 12.0),
                Some(16.0),
                None,
            )
            .modal_exempt(true)
            .children(cards)
    })
}
