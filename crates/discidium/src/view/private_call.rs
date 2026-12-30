use discidium_core::model::{ChannelId, MessageId};
use rune::{El, ScrollSpec, col, row, text};

use super::avatar;
use super::controls::{Face, Tone, button, face, icon_button, note, popover, text_button};
use super::voice_channel::{FACE, person};
use crate::icons;
use crate::palette::{NAME, Palette, SMALL, SMALL_STRONG};
use crate::snapshot::{CallAction, ChannelView, VoiceUser};
use crate::state::calls::Incoming;
use crate::state::video::Room;
use crate::state::{ClientScreen, State};

fn ringing(s: &State, user: &VoiceUser, p: &Palette) -> El {
    let id = user.id;
    let image = user.avatar.as_deref().and_then(|url| s.images.get(url));
    col()
        .key(format!("absent-{id}"))
        .w(112.0)
        .pt(10.0)
        .pb(8.0)
        .px(6.0)
        .gap(8.0)
        .items_center()
        .child(avatar(&user.initials, id.get(), FACE, image).opacity(0.6))
        .child(
            text(user.name.as_str())
                .font(SMALL_STRONG)
                .color(p.muted)
                .truncate(),
        )
        .child(text("Ringing").font(SMALL).color(p.faint))
}

pub(super) fn stage(
    s: &State,
    client: &ClientScreen,
    channel: &ChannelView,
    p: &Palette,
) -> Option<El> {
    let id = channel.id;
    if s.call_here().is_some_and(|call| call.channel == id) {
        return s
            .scene()
            .map(|scene| super::stage::view(s, client, channel, &scene, p));
    }
    let call = channel.call.as_ref()?;
    let session = client.session.id();
    let room = Room {
        channel: id,
        open: true,
    };
    let people = row()
        .key("callers")
        .w_full()
        .max_h(280.0)
        .gap(4.0)
        .justify_center()
        .items_start()
        .flex_wrap()
        .scroll(ScrollSpec::default())
        .children(call.people.iter().map(|user| person(s, room, user, p)))
        .children(call.ringing.iter().map(|user| ringing(s, user, p)));
    let controls = if call.unavailable {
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
    Some(
        col()
            .key("call-lobby")
            .w_full()
            .shrink_by(0.0)
            .padding(16.0)
            .gap(14.0)
            .center()
            .fill(p.rail)
            .border_sides([0.0, 0.0, 1.0, 0.0], p.separator)
            .child(people)
            .child(controls),
    )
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
                                .truncate()
                                .help_when_truncated(title),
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
