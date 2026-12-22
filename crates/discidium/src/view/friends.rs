use discidium_core::model::RelationshipKind;
use rune::{Color, Cursor, El, ScrollSpec, col, el, row, text, text_input};

use super::avatar;
use crate::images::Images;
use crate::palette::{BODY, LABEL, NAME, Palette, SMALL};
use crate::snapshot::{FriendItem, FriendsTab};
use crate::state::{ClientScreen, State};

fn tab(label: String, tab: FriendsTab, current: FriendsTab, p: &Palette) -> El {
    let key = match tab {
        FriendsTab::Online => "friends-online",
        FriendsTab::All => "friends-all",
        FriendsTab::Pending => "friends-pending",
        FriendsTab::Add => "friends-add",
    };
    row()
        .key(key)
        .h(28.0)
        .px(10.0)
        .center_y()
        .radius(4.0)
        .fill(if tab == current {
            p.selected
        } else {
            Color::TRANSPARENT
        })
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("tab")
        .label(label.clone())
        .focusable(true)
        .on_press(move |s: &mut State| s.show_friends(Some(tab)))
        .child(text(label).font(BODY).color(p.text))
}

fn action(key: String, label: &str, color: Color, p: &Palette) -> El {
    row()
        .key(key)
        .h(30.0)
        .px(12.0)
        .center_y()
        .radius(15.0)
        .fill(p.sidebar)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .child(text(label.to_owned()).font(SMALL).color(color))
}

fn friend_row(friend: &FriendItem, platforms: bool, images: &Images, p: &Palette) -> El {
    let id = friend.id;
    let image = friend.avatar.as_deref().and_then(|url| images.get(url));
    let subtitle = match friend.kind {
        RelationshipKind::Incoming => "Incoming friend request".to_owned(),
        RelationshipKind::Outgoing => "Outgoing friend request".to_owned(),
        RelationshipKind::Friend
        | RelationshipKind::None
        | RelationshipKind::Blocked
        | RelationshipKind::Unknown(_) => crate::format::status_label(friend.status).to_owned(),
    };
    let mut actions = row().gap(8.0);
    match friend.kind {
        RelationshipKind::Incoming => {
            actions = actions
                .child(
                    action(format!("accept-{id}"), "Accept", p.online, p)
                        .on_press(move |s: &mut State| s.accept_friend(id)),
                )
                .child(
                    action(format!("ignore-{id}"), "Ignore", p.danger, p)
                        .on_press(move |s: &mut State| s.remove_friend(id)),
                );
        }
        RelationshipKind::Outgoing => {
            actions = actions.child(
                action(format!("cancel-{id}"), "Cancel", p.danger, p)
                    .on_press(move |s: &mut State| s.remove_friend(id)),
            );
        }
        RelationshipKind::Friend
        | RelationshipKind::None
        | RelationshipKind::Blocked
        | RelationshipKind::Unknown(_) => {
            actions = actions.child(
                action(format!("message-{id}"), "Message", p.text, p)
                    .on_press(move |s: &mut State| s.open_dm(id)),
            );
        }
    }
    row()
        .key(format!("friend-{id}"))
        .w_full()
        .h(60.0)
        .px(12.0)
        .gap(12.0)
        .center_y()
        .radius(8.0)
        .hover(p.hover)
        .border_sides([1.0, 0.0, 0.0, 0.0], p.separator)
        .child(
            el().size(36.0, 36.0)
                .child(avatar(&friend.initials, id.get(), 36.0, image))
                .child(
                    el().size(14.0, 14.0)
                        .radius(7.0)
                        .border(2.0, p.chat)
                        .fill(p.status(friend.status))
                        .absolute(24.0, 24.0),
                ),
        )
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .child(text(friend.name.as_str()).font(NAME).color(p.text))
                        .children(
                            (platforms && !friend.platforms.is_empty())
                                .then(|| super::sidebar::platform_badges(&friend.platforms, p)),
                        )
                        .child(
                            text(friend.username.as_str())
                                .font(SMALL)
                                .color(p.faint)
                                .truncate(),
                        ),
                )
                .child(text(subtitle).font(SMALL).color(p.muted)),
        )
        .child(actions)
}

fn add_friend(client: &ClientScreen, p: &Palette) -> El {
    col()
        .w_full()
        .max_w(560.0)
        .px(32.0)
        .py(24.0)
        .gap(12.0)
        .child(
            text("Add someone by their Discord username.")
                .font(BODY)
                .color(p.muted),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    text_input(&client.friend_field, BODY)
                        .single_line()
                        .key("friend-username")
                        .label("Username")
                        .placeholder("Username", p.faint)
                        .color(p.text)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .padding(10.0)
                        .radius(6.0)
                        .fill(p.rail)
                        .on_edit(|s: &mut State| s.friend_field())
                        .on_submit(|s: &mut State, _tx| s.request_friend()),
                )
                .child(
                    row()
                        .key("friend-request")
                        .h(40.0)
                        .px(16.0)
                        .center()
                        .radius(6.0)
                        .fill(p.accent)
                        .hover(p.hover)
                        .cursor(Cursor::Pointer)
                        .role("button")
                        .label("Send friend request")
                        .focusable(true)
                        .on_press(|s: &mut State| s.request_friend())
                        .child(text("Send friend request").font(NAME).color(Color::WHITE)),
                ),
        )
}

pub fn view(client: &ClientScreen, platforms: bool, images: &Images, p: &Palette) -> El {
    let current = client.friends_tab;
    let friends = &client.snapshot.friends;
    let pending = friends
        .iter()
        .filter(|friend| friend.shown_in(FriendsTab::Pending))
        .count();
    let tabs = row()
        .key("friends-tabs")
        .w_full()
        .h(48.0)
        .px(16.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.separator)
        .child(text("Friends").font(NAME).color(p.text).mr(8.0))
        .child(tab("Online".to_owned(), FriendsTab::Online, current, p))
        .child(tab("All".to_owned(), FriendsTab::All, current, p))
        .child(tab(
            if pending > 0 {
                format!("Pending ({pending})")
            } else {
                "Pending".to_owned()
            },
            FriendsTab::Pending,
            current,
            p,
        ))
        .children(
            client
                .session
                .capabilities()
                .relationships
                .then(|| tab("Add friend".to_owned(), FriendsTab::Add, current, p)),
        );
    if current == FriendsTab::Add {
        return col()
            .key("friends")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(tabs)
            .child(add_friend(client, p));
    }
    let shown: Vec<&FriendItem> = friends
        .iter()
        .filter(|friend| friend.shown_in(current))
        .collect();
    let heading = match current {
        FriendsTab::Online => format!("ONLINE — {}", shown.len()),
        FriendsTab::All => format!("ALL FRIENDS — {}", shown.len()),
        FriendsTab::Pending => format!("PENDING — {}", shown.len()),
        FriendsTab::Add => String::new(),
    };
    let list = col()
        .key("friends-list")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .px(20.0)
        .py(16.0)
        .scroll(ScrollSpec::default())
        .child(text(heading).font(LABEL).color(p.faint).mb(8.0))
        .children(
            shown
                .into_iter()
                .map(|friend| friend_row(friend, platforms, images, p)),
        );
    col()
        .key("friends")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(tabs)
        .child(list)
}
