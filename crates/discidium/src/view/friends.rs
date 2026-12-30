use discidium_core::model::RelationshipKind;
use rune::{Color, Cursor, El, ScrollSpec, Tx, col, el, icon, row, text, text_input};

use super::artwork;
use super::controls::{
    Face, Tone, button, divider, empty, face, icon_button, name_badges, note, platform_badges,
    section, spinner, status_line, strong, with_scroll_bar,
};
use crate::format::elapsed;
use crate::icons;
use crate::images::Images;
use crate::palette::{BODY, NAME, Palette, SMALL, SMALL_STRONG, TIME, TITLE};
use crate::snapshot::{FriendItem, FriendsTab};
use crate::state::{ClientScreen, ContextTarget, Pressed, Spot, State, unix_ms};

fn tab(label: &str, count: usize, tab: FriendsTab, current: FriendsTab, p: &Palette) -> El {
    let key = match tab {
        FriendsTab::Online => "friends-online",
        FriendsTab::All => "friends-all",
        FriendsTab::Pending => "friends-pending",
        FriendsTab::Add => "friends-add",
    };
    let selected = tab == current;
    let add = tab == FriendsTab::Add;
    let mut entry = row()
        .key(key)
        .h(30.0)
        .px(12.0)
        .gap(6.0)
        .center_y()
        .radius(8.0)
        .fill(match (add, selected) {
            (true, false) => p.accent,
            (true, true) => p.accent.alpha(0.25),
            (false, true) => p.selected,
            (false, false) => Color::TRANSPARENT,
        })
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("tab")
        .label(label.to_owned())
        .focusable(true)
        .on_press(move |s: &mut State| s.show_friends(Some(tab)))
        .child(
            text(label.to_owned())
                .font(SMALL_STRONG)
                .color(if selected || add { p.heading } else { p.muted }),
        );
    if count > 0 {
        entry = entry.child(super::badge(u32::try_from(count).unwrap_or(u32::MAX), p));
    }
    entry
}

fn action(key: String, label: &str, glyph: &'static rune::Icon, p: &Palette) -> El {
    icon_button(key, label, glyph, 36.0, p).radius(18.0)
}

fn friend_row(
    friend: &FriendItem,
    first: bool,
    platforms: bool,
    images: &Images,
    p: &Palette,
) -> El {
    let id = friend.id;
    let detail = |label: &str| {
        text(label)
            .font(SMALL)
            .color(p.muted)
            .truncate()
            .shrink()
            .min_w(0.0)
    };
    let subtitle = match friend.kind {
        RelationshipKind::Incoming => Some(detail("Wants to be your friend")),
        RelationshipKind::Outgoing => Some(detail("Friend request sent")),
        RelationshipKind::Friend
        | RelationshipKind::None
        | RelationshipKind::Blocked
        | RelationshipKind::Unknown(_) => friend
            .activity
            .as_ref()
            .map(|line| status_line(line, SMALL, p.muted, p.online)),
    };
    let actions = match friend.kind {
        RelationshipKind::Incoming => row()
            .child(
                action(format!("accept-{id}"), "Accept", &icons::CHECK, p)
                    .on_press(move |s: &mut State| s.accept_friend(id)),
            )
            .child(
                action(format!("ignore-{id}"), "Ignore", &icons::CLOSE, p)
                    .on_press(move |s: &mut State| s.remove_friend(id)),
            ),
        RelationshipKind::Outgoing => row().child(
            action(format!("cancel-{id}"), "Cancel request", &icons::CLOSE, p)
                .on_press(move |s: &mut State| s.remove_friend(id)),
        ),
        RelationshipKind::Friend
        | RelationshipKind::None
        | RelationshipKind::Blocked
        | RelationshipKind::Unknown(_) => row()
            .child(
                action(format!("message-{id}"), "Message", &icons::CHAT, p)
                    .on_press(move |s: &mut State| s.open_dm(id)),
            )
            .child(
                action(format!("friend-more-{id}"), "More", &icons::MORE, p).on_press(
                    move |s: &mut State, tx: &mut Tx| {
                        s.open_context(ContextTarget::Friend(id), Spot::of(tx));
                    },
                ),
            ),
    };
    let befriended = friend.kind == RelationshipKind::Friend;
    let mut row_ = row()
        .key(format!("friend-{id}"))
        .w_full()
        .h(60.0)
        .px(10.0)
        .gap(12.0)
        .center_y()
        .radius(8.0)
        .hover(p.hover)
        .hover_group()
        .on_secondary_press(move |s: &mut State, press, _tx: &mut Tx| {
            if befriended {
                s.open_context(ContextTarget::Friend(id), Spot::from(press));
            } else {
                s.open_profile(id, Spot::from(press).into());
            }
        });
    if befriended {
        row_ = super::prefetch(row_, super::Destination::Friend(id))
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut State| s.open_dm(id));
    }
    let line = row_
        .child(face(
            &Face {
                initials: &friend.initials,
                seed: id.get(),
                image: friend.avatar.as_deref().and_then(|url| images.get(url)),
                status: Some(friend.status),
            },
            36.0,
            p.chat,
            p,
        ))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(
                            text(friend.name.as_str())
                                .font(NAME)
                                .color(p.heading)
                                .truncate()
                                .shrink()
                                .min_w(0.0),
                        )
                        .children(name_badges(
                            false,
                            platform_badges(platforms, &friend.platforms, p),
                            friend.tag.as_ref(),
                            images,
                            p,
                        ))
                        .child(
                            text(friend.username.as_str())
                                .font(SMALL)
                                .color(p.faint)
                                .truncate()
                                .shrink()
                                .min_w(0.0)
                                .group_opacity(0.0, 1.0),
                        ),
                )
                .children(subtitle),
        )
        .child(actions.gap(4.0));
    col()
        .key(format!("friend-row-{id}"))
        .w_full()
        .children((!first).then(|| el().w_full().px(10.0).child(divider(p))))
        .child(line)
}

fn add_friend(client: &ClientScreen, p: &Palette) -> El {
    col()
        .w_full()
        .max_w(640.0)
        .padding(24.0)
        .gap(6.0)
        .child(text("Add friend").font(TITLE).color(p.heading))
        .child(note("You can add friends by their Discord username.", p))
        .child(
            row()
                .w_full()
                .mt(10.0)
                .h(52.0)
                .pl(14.0)
                .pr(8.0)
                .gap(8.0)
                .center_y()
                .radius(10.0)
                .fill(p.input)
                .border(1.0, p.outline)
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
                        .on_edit(|s: &mut State| s.friend_field())
                        .on_submit(|s: &mut State, _tx| s.request_friend()),
                )
                .child(
                    button("friend-request", "Send friend request", Tone::Primary, p)
                        .on_press(|s: &mut State| s.request_friend()),
                ),
        )
}

fn header(client: &ClientScreen, width: f32, p: &Palette) -> El {
    let current = client.friends_tab;
    let incoming = client
        .snapshot
        .friends
        .iter()
        .filter(|friend| friend.kind == RelationshipKind::Incoming)
        .count();
    row()
        .key("friends-tabs")
        .w_full()
        .h(48.0)
        .pl(16.0)
        .pr(12.0)
        .gap(6.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.separator)
        .children((width >= 480.0).then(|| {
            row()
                .key("friends-heading")
                .gap(6.0)
                .center_y()
                .child(icon(&icons::FRIENDS, 20.0).color(p.faint))
                .child(strong("Friends", p).ml(2.0))
                .child(el().size(1.0, 20.0).mx(6.0).fill(p.outline))
        }))
        .child(tab("Online", 0, FriendsTab::Online, current, p))
        .child(tab("All", 0, FriendsTab::All, current, p))
        .child(tab("Pending", incoming, FriendsTab::Pending, current, p))
        .children(
            client
                .session
                .capabilities()
                .relationships
                .then(|| tab("Add friend", 0, FriendsTab::Add, current, p)),
        )
}

fn search_box(client: &ClientScreen, p: &Palette) -> El {
    row()
        .w_full()
        .h(38.0)
        .px(12.0)
        .gap(10.0)
        .center_y()
        .radius(8.0)
        .fill(p.input)
        .border(1.0, p.separator)
        .child(icon(&icons::SEARCH, 16.0).color(p.faint))
        .child(
            text_input(&client.friend_search, BODY)
                .single_line()
                .key("friend-search")
                .label("Search friends")
                .placeholder("Search", p.faint)
                .color(p.text)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .on_edit(|s: &mut State| s.friend_search()),
        )
}

fn active_card(friend: &FriendItem, images: &Images, p: &Palette) -> Option<El> {
    let (playing, rest) = friend.playing.split_first()?;
    let id = friend.id;
    let mut summary = playing.name.clone();
    if let Some(since) = playing.since_ms {
        summary = format!("{summary} for {}", elapsed(since, unix_ms()));
    }
    let detailed = playing.detail.is_some() || playing.state.is_some();
    let head = row()
        .w_full()
        .gap(12.0)
        .center_y()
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
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text(friend.name.as_str())
                        .font(NAME)
                        .color(p.heading)
                        .truncate(),
                )
                .child(text(summary).font(TIME).color(p.muted).truncate()),
        )
        .children(
            (!detailed && (playing.image.is_some() || playing.game_icon.is_some()))
                .then(|| artwork::cover(playing, images, 32.0, p)),
        );
    let mut card = col()
        .key(format!("active-{id}"))
        .w_full()
        .padding(14.0)
        .gap(12.0)
        .radius(12.0)
        .fill(p.card)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(friend.name.clone())
        .focusable(true)
        .on_press(move |s: &mut State, tx: &mut Tx| s.open_profile(id, Pressed::of(tx)))
        .child(head);
    let details = if detailed { &friend.playing[..] } else { rest };
    for playing in details {
        let cover = artwork::cover(playing, images, 40.0, p);
        let title = playing.detail.as_ref().unwrap_or(&playing.name);
        card =
            card.child(divider(p)).child(
                row().w_full().gap(12.0).center_y().child(cover).child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .child(
                            text(title.as_str())
                                .font(SMALL_STRONG)
                                .color(p.text)
                                .truncate(),
                        )
                        .children(playing.state.as_ref().map(|state| {
                            text(state.as_str()).font(TIME).color(p.muted).truncate()
                        })),
                ),
            );
    }
    Some(super::prefetch(card, super::Destination::Profile(id)))
}

fn active_now(client: &ClientScreen, images: &Images, p: &Palette) -> El {
    let playing: Vec<El> = client
        .snapshot
        .friends
        .iter()
        .filter(|friend| friend.shown_in(FriendsTab::Online))
        .filter_map(|friend| active_card(friend, images, p))
        .collect();
    let pane = col()
        .key("active-now")
        .w(320.0)
        .h_full()
        .min_h(0.0)
        .padding(16.0)
        .gap(12.0)
        .border_sides([0.0, 0.0, 0.0, 1.0], p.separator)
        .scroll(ScrollSpec::default())
        .child(text("Active now").font(TITLE).color(p.heading));
    if playing.is_empty() {
        return with_scroll_bar(
            pane.child(note(
                "When a friend plays a game or listens to music, it shows up here.",
                p,
            )),
            p,
        );
    }
    with_scroll_bar(pane.children(playing), p)
}

fn list(client: &ClientScreen, platforms: bool, images: &Images, p: &Palette) -> El {
    let current = client.friends_tab;
    let pane = col().grow(1.0).shrink().min_w(0.0).h_full().min_h(0.0);
    let here: Vec<&FriendItem> = client
        .snapshot
        .friends
        .iter()
        .filter(|friend| friend.shown_in(current))
        .collect();
    if here.is_empty() {
        let (title, detail) = match current {
            FriendsTab::Online => (
                "Nobody's online",
                "Friends show up here when they're around.",
            ),
            FriendsTab::Pending => (
                "No pending requests",
                "Friend requests you send or get show up here.",
            ),
            FriendsTab::All | FriendsTab::Add => (
                "No friends yet",
                "Add someone by their username to start talking.",
            ),
        };
        return pane.child(empty(&icons::FRIENDS, title, detail, p).key("friends-empty"));
    }
    let shown: Vec<&FriendItem> = here
        .into_iter()
        .filter(|friend| friend.matches(&client.friend_search.text))
        .collect();
    let heading = match current {
        FriendsTab::Online => "Online",
        FriendsTab::All | FriendsTab::Add => "All friends",
        FriendsTab::Pending => "Pending",
    };
    let heading = if shown.is_empty() {
        "No friends by that name".to_owned()
    } else {
        format!("{heading} — {}", shown.len())
    };
    pane.child(el().w_full().px(24.0).pt(16.0).child(search_box(client, p)))
        .child(with_scroll_bar(
            col()
                .key("friends-list")
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .px(14.0)
                .py(16.0)
                .scroll(ScrollSpec::default())
                .child(section(&heading, p).px(10.0).mb(8.0))
                .children(
                    shown.into_iter().enumerate().map(|(index, friend)| {
                        friend_row(friend, index == 0, platforms, images, p)
                    }),
                ),
            p,
        ))
}

pub fn bot_home(p: &Palette) -> El {
    col()
        .key("bot-home")
        .grow(1.0)
        .h_full()
        .center()
        .child(empty(
            &icons::CHAT,
            "No conversation open",
            "Pick a server, or press + to find someone by name.",
            p,
        ))
}

pub fn view(s: &State, client: &ClientScreen, width: f32, roomy: bool, p: &Palette) -> El {
    let mut body = row().w_full().grow(1.0).shrink().min_h(0.0);
    body = if client.friends_tab == FriendsTab::Add {
        body.child(add_friend(client, p))
    } else if client.snapshot.me.is_none() {
        body.center().child(
            spinner(28.0, p)
                .key("friends-loading")
                .label("Loading friends"),
        )
    } else {
        body.child(list(client, s.settings.platform_indicators, &s.images, p))
            .children(
                (roomy && client.search().is_none()).then(|| active_now(client, &s.images, p)),
            )
    };
    col()
        .key("friends")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .child(header(client, width, p))
        .child(body)
}
