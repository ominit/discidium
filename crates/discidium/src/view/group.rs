use discidium_core::model::RelationshipKind;
use rune::{Color, Cursor, El, ScrollSpec, TextEdit, col, el, icon, row, text, text_input};

use super::controls::{Face, Tone, button, dialog, face, note};
use crate::icons;
use crate::images::Images;
use crate::palette::{BODY, BODY_STRONG, Palette, SMALL, TITLE};
use crate::snapshot::FriendItem;
use crate::state::groups::MOST_PEOPLE;
use crate::state::{ClientScreen, GroupDialog, State};

pub(super) fn person(friend: &FriendItem, chosen: bool, images: &Images, p: &Palette) -> El {
    let id = friend.id;
    row()
        .key(format!("invite-{id}"))
        .w_full()
        .h(44.0)
        .px(8.0)
        .gap(12.0)
        .center_y()
        .radius(8.0)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("checkbox")
        .label(friend.name.clone())
        .checked(chosen)
        .focusable(true)
        .child(face(
            &Face {
                initials: &friend.initials,
                seed: id.get(),
                image: friend.avatar.as_deref().and_then(|url| images.get(url)),
                status: Some(friend.status),
            },
            32.0,
            p.card,
            p,
        ))
        .child(
            text(friend.name.as_str())
                .font(BODY_STRONG)
                .color(p.heading)
                .truncate()
                .shrink()
                .min_w(0.0),
        )
        .child(
            text(friend.username.as_str())
                .font(SMALL)
                .color(p.muted)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(
            el().size(20.0, 20.0)
                .radius(5.0)
                .center()
                .fill(if chosen { p.accent } else { Color::TRANSPARENT })
                .border(1.0, if chosen { p.accent } else { p.faint })
                .children(chosen.then(|| icon(&icons::CHECK, 14.0).color(Color::WHITE))),
        )
}

pub(super) fn search_field(query: &TextEdit, key: &'static str, p: &Palette) -> El {
    text_input(query, BODY)
        .single_line()
        .key(key)
        .label("Search friends")
        .placeholder("Search friends", p.faint)
        .color(p.text)
        .w_full()
        .padding(10.0)
        .radius(8.0)
        .fill(p.chat)
        .border(1.0, p.outline)
}

pub fn view(group: &GroupDialog, client: &ClientScreen, images: &Images, p: &Palette) -> El {
    let friends: Vec<&FriendItem> = client
        .snapshot
        .friends
        .iter()
        .filter(|friend| {
            friend.kind == RelationshipKind::Friend && friend.matches(&group.query.text)
        })
        .collect();
    let left = MOST_PEOPLE.saturating_sub(group.chosen.len());
    let hint = match left {
        0 => "That's everyone who fits in a group.".to_owned(),
        MOST_PEOPLE => format!("Pick up to {MOST_PEOPLE} friends."),
        1 => "You can add 1 more friend.".to_owned(),
        left => format!("You can add {left} more friends."),
    };
    let mut list = col()
        .key("group-friends")
        .w_full()
        .h(260.0)
        .my(8.0)
        .gap(1.0)
        .scroll(ScrollSpec::default());
    list = if friends.is_empty() {
        list.child(note("No friends by that name", p).padding(8.0))
    } else {
        list.children(friends.into_iter().map(|friend| {
            let id = friend.id;
            person(friend, group.chosen.contains(&id), images, p)
                .on_press(move |s: &mut State| s.toggle_recipient(id))
        }))
    };
    let action = if group.chosen.len() > 1 {
        "Create group"
    } else {
        "Open conversation"
    };
    let card = col()
        .w(440.0)
        .padding(20.0)
        .gap(4.0)
        .child(text("New conversation").font(TITLE).color(p.heading))
        .child(note(&hint, p))
        .child(
            search_field(&group.query, "group-field", p)
                .mt(10.0)
                .on_edit(|s: &mut State| s.group_field())
                .on_submit(|s: &mut State, _tx| s.start_conversation()),
        )
        .child(list)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .justify_end()
                .child(
                    button("group-cancel", "Cancel", Tone::Secondary, p)
                        .on_press(|s: &mut State| s.close_group()),
                )
                .child(
                    button("group-create", action, Tone::Primary, p)
                        .opacity(if group.chosen.is_empty() { 0.5 } else { 1.0 })
                        .on_press(|s: &mut State| s.start_conversation()),
                ),
        );
    dialog(
        "group-dialog",
        "New conversation",
        p,
        |s: &mut State| s.close_group(),
        card,
    )
}
