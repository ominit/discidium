use rune::{El, Side, Tx, el, row, text};

use super::controls::{at_spot, menu, menu_divider, menu_item};
use crate::icons;
use crate::images::Images;
use crate::palette::{Palette, TITLE};
use crate::snapshot::{ChannelView, Delivery, MessageItem};
use crate::state::{ClientScreen, State};

const QUICK: usize = 4;

fn quick_reactions(
    message: &MessageItem,
    channel: &ChannelView,
    images: &Images,
    p: &Palette,
) -> El {
    let id = message.id;
    row().w_full().gap(6.0).pb(6.0).children(
        channel
            .reaction_choices
            .iter()
            .take(QUICK)
            .enumerate()
            .map(|(index, choice)| {
                let image = choice.image.as_deref().and_then(|url| images.get(url));
                el().key(format!("pick-{id}-{index}"))
                    .grow(1.0)
                    .h(40.0)
                    .radius(8.0)
                    .center()
                    .fill(p.hover)
                    .hover(p.selected)
                    .cursor(rune::Cursor::Pointer)
                    .role("menuitem")
                    .label(format!("React with {}", choice.label))
                    .focusable(true)
                    .on_press(move |s: &mut State| s.react(id, index))
                    .child(image.map_or_else(
                        || text(choice.label.as_str()).font(TITLE).color(p.text),
                        |image| el().size(22.0, 22.0).pixels(image.pixels()),
                    ))
            }),
    )
}

pub(super) fn view(client: &ClientScreen, images: &Images, p: &Palette) -> Option<El> {
    let id = client.menu?;
    let message = client.message(id)?;
    let channel = client.snapshot.channel.as_ref()?;
    let sent = message.delivery == Delivery::Sent;
    let mut list = menu("message-actions", p)
        .label("Message actions")
        .modal(true, |s: &mut State| s.close_message_menu())
        .modal_secondary_repost(true);
    if sent {
        list = list
            .child(quick_reactions(message, channel, images, p))
            .child(
                menu_item(
                    format!("react-{id}"),
                    "Add reaction",
                    Some(&icons::EMOJI),
                    false,
                    p,
                )
                .on_press(move |s: &mut State| s.react_with_any(id)),
            );
        if channel.can_send {
            list = list.child(
                menu_item(
                    format!("reply-{id}"),
                    "Reply",
                    Some(&icons::REPLY),
                    false,
                    p,
                )
                .on_press(move |s: &mut State| s.reply_to(id)),
            );
        }
        list = list.child(
            menu_item(
                format!("forward-{id}"),
                "Forward",
                Some(&icons::FORWARD),
                false,
                p,
            )
            .on_press(move |s: &mut State| s.start_forward(id)),
        );
    }
    if message.editable() {
        list = list.child(
            menu_item(
                format!("edit-{id}"),
                "Edit message",
                Some(&icons::PENCIL),
                false,
                p,
            )
            .on_press(move |s: &mut State| s.start_edit(id)),
        );
    }
    if channel.threadable && sent {
        list = list.child(
            menu_item(
                format!("thread-{id}"),
                "Start a thread",
                Some(&icons::THREAD),
                false,
                p,
            )
            .on_press(move |s: &mut State| s.start_thread(id)),
        );
    }
    list = list.child(menu_divider(p));
    if !message.raw.is_empty() {
        let raw = message.raw.clone();
        list = list.child(
            menu_item(
                format!("copy-{id}"),
                "Copy text",
                Some(&icons::COPY),
                false,
                p,
            )
            .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                tx.copy(raw.clone());
                s.close_message_menu();
            }),
        );
    }
    if sent {
        let link = message.link.clone();
        list = list
            .child(
                menu_item(
                    format!("link-{id}"),
                    "Copy message link",
                    Some(&icons::LINK),
                    false,
                    p,
                )
                .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                    tx.copy(link.clone());
                    s.close_message_menu();
                }),
            )
            .child(
                menu_item(
                    format!("unread-{id}"),
                    "Mark unread",
                    Some(&icons::MARK_UNREAD),
                    false,
                    p,
                )
                .on_press(move |s: &mut State| s.mark_unread(id)),
            );
    }
    if channel.can_pin && sent {
        let pinned = message.pinned;
        list = list.child(
            menu_item(
                format!("pin-message-{id}"),
                if pinned {
                    "Unpin message"
                } else {
                    "Pin message"
                },
                Some(&icons::PIN),
                false,
                p,
            )
            .on_press(move |s: &mut State| s.set_pinned(id, !pinned)),
        );
    }
    if !message.own {
        let author = message.author_id;
        list = list.child(
            menu_item(
                format!("dm-{id}"),
                &format!("Message {}", message.author),
                Some(&icons::CHAT),
                false,
                p,
            )
            .on_press(move |s: &mut State| s.open_dm(author)),
        );
    }
    if sent && (message.own || channel.can_moderate) {
        list = list.child(menu_divider(p)).child(
            menu_item(
                format!("delete-{id}"),
                "Delete message",
                Some(&icons::TRASH),
                true,
                p,
            )
            .on_press(move |s: &mut State| s.delete(id)),
        );
    }
    Some(at_spot(list, Side::Bottom))
}
