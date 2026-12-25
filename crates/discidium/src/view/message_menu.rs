use discidium_core::model::MessageId;
use discidium_plugin::Slot;
use rune::{El, Icon, Side, Tx, el, row, text};

use super::controls::{at_spot, menu, menu_divider, menu_item, note};
use super::message::for_plugins;
use super::palette;
use super::pieces::{self, Brush, Buttons};
use crate::icons;
use crate::images::Images;
use crate::palette::{Palette, TITLE};
use crate::plugins::Plugins;
use crate::snapshot::{ChannelView, Delivery, MessageItem, Place};
use crate::state::{ClientScreen, Spot, State};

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
                    .h(36.0)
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

fn item(
    key: &str,
    id: MessageId,
    label: &str,
    glyph: &'static Icon,
    danger: bool,
    press: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    menu_item(format!("{key}-{id}"), label, Some(glyph), danger, palette()).on_press(press)
}

fn copies(key: &str, id: MessageId, label: &str, glyph: &'static Icon, copied: String) -> El {
    item(key, id, label, glyph, false, move |s, tx| {
        tx.copy(copied.clone());
        s.close_message_menu();
    })
}

fn answers(message: &MessageItem, channel: &ChannelView) -> Vec<El> {
    let id = message.id;
    let sent = message.delivery == Delivery::Sent;
    let reply = item("reply", id, "Reply", &icons::REPLY, false, move |s, _tx| {
        s.reply_to(id);
    });
    let forward = item(
        "forward",
        id,
        "Forward",
        &icons::FORWARD,
        false,
        move |s, _tx| s.start_forward(id),
    );
    let edit = item(
        "edit",
        id,
        "Edit message",
        &icons::PENCIL,
        false,
        move |s, _tx| s.start_edit(id),
    );
    let end = item(
        "end-poll",
        id,
        "End poll",
        &icons::POLL,
        false,
        move |s, _tx| {
            s.end_poll(id);
        },
    );
    let thread = item(
        "thread",
        id,
        "Start a thread",
        &icons::THREAD,
        false,
        move |s, _tx| s.start_thread(id),
    );
    [
        (sent && channel.can_send).then_some(reply),
        sent.then_some(forward),
        message.editable().then_some(edit),
        (sent && message.own && message.poll.as_ref().is_some_and(|poll| poll.open)).then_some(end),
        (sent && channel.threadable && message.thread.is_none() && message.system.is_none())
            .then_some(thread),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn tools(message: &MessageItem, channel: &ChannelView) -> Vec<El> {
    let id = message.id;
    let mut list = Vec::new();
    if !message.raw.is_empty() {
        list.push(copies(
            "copy",
            id,
            "Copy text",
            &icons::COPY,
            message.raw.clone(),
        ));
    }
    if message.delivery != Delivery::Sent {
        return list;
    }
    let link = message.link.clone();
    list.push(copies("link", id, "Copy message link", &icons::LINK, link));
    list.push(copies(
        "copy-id",
        id,
        "Copy message ID",
        &icons::ID,
        id.to_string(),
    ));
    list.push(item(
        "unread",
        id,
        "Mark unread",
        &icons::MARK_UNREAD,
        false,
        move |s, _tx| s.mark_unread(id),
    ));
    if channel.can_pin {
        let pinned = message.pinned;
        let label = if pinned {
            "Unpin message"
        } else {
            "Pin message"
        };
        list.push(item(
            "pin-message",
            id,
            label,
            &icons::PIN,
            false,
            move |s, _tx| s.set_pinned(id, !pinned),
        ));
    }
    if !message.own {
        let author = message.author_id;
        list.push(item(
            "dm",
            id,
            &format!("Message {}", message.author),
            &icons::CHAT,
            false,
            move |s, _tx| s.open_dm(author),
        ));
    }
    list
}

fn from_plugins(
    message: &MessageItem,
    channel: &ChannelView,
    plugins: &Plugins,
    images: &Images,
    p: &Palette,
) -> Vec<El> {
    let Some(shown) = for_plugins(channel, message) else {
        return Vec::new();
    };
    pieces::draw(plugins, &Slot::MessageTools(&shown)).paint(&Brush {
        place: format!("menu-{}", message.id),
        buttons: Buttons::Menu,
        words: &|text| note(text, p),
        images,
        ring: p.popover,
        p,
    })
}

pub(super) fn view(
    client: &ClientScreen,
    plugins: &Plugins,
    images: &Images,
    p: &Palette,
) -> Option<El> {
    let id = client.menu?;
    let message = client.message(id)?;
    let channel = client.snapshot.channel.as_ref()?;
    let sent = message.delivery == Delivery::Sent;
    let react = sent.then(|| {
        vec![
            quick_reactions(message, channel, images, p),
            item(
                "react",
                id,
                "Add reaction",
                &icons::EMOJI,
                false,
                move |s, _tx| s.react_with_any(id),
            ),
        ]
    });
    let delete = (sent && message.can_delete(channel)).then(|| {
        vec![item(
            "delete",
            id,
            "Delete message",
            &icons::TRASH,
            true,
            move |s, _tx| s.delete(id),
        )]
    });
    let author = message.author_id;
    let manage = match client.place {
        Place::Guild(guild) if sent => {
            let powers = client.session.cache().member_powers(guild, author);
            (powers.any() && !message.own).then(|| {
                vec![item(
                    "manage",
                    id,
                    &format!("Manage {}", message.author),
                    &icons::SHIELD,
                    false,
                    move |s, tx| s.open_member_menu(author, Spot::of(tx)),
                )]
            })
        }
        Place::Guild(_) | Place::Home => None,
    };
    let groups = [
        react.unwrap_or_default(),
        answers(message, channel),
        tools(message, channel),
        manage.unwrap_or_default(),
        from_plugins(message, channel, plugins, images, p),
        delete.unwrap_or_default(),
    ];
    let mut list = menu("message-actions", p)
        .label("Message actions")
        .modal(true, |s: &mut State| s.close_message_menu())
        .modal_secondary_repost(true);
    for (index, group) in groups
        .into_iter()
        .filter(|group| !group.is_empty())
        .enumerate()
    {
        list = list
            .children((index > 0).then(|| menu_divider(p)))
            .children(group);
    }
    Some(at_spot(list, Side::Right))
}
