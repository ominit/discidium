use discidium_core::ConnectionState;
use discidium_core::model::{ChannelId, Permissions, ServerTag};
use rune::{Color, Cursor, Drag, El, Icon, ScrollSpec, Tx, col, el, icon, row, text};

use super::controls::{
    Face, face, icon_button, minimum_device_room, platform_badges_within, server_tag, side_list,
    tag, talking_ring,
};
use super::title_bar::HEIGHT;
use super::{avatar, badge, rail};
use crate::icons;
use crate::images::Images;
use crate::palette::{CHANNEL, CHANNEL_UNREAD, LABEL, NAME, Palette, SMALL, SMALL_STRONG, TIME};
use crate::snapshot::{CallMark, ChannelItem, ChannelLook, Place, VoiceUser};
use crate::state::stage::Spotted;
use crate::state::{ClientScreen, ContextTarget, Popover, Pressed, SettingsPage, Spot, State};

pub(super) const PANEL: f32 = 56.0;
const TOOL: f32 = 32.0;

const NARROWEST: f32 = 180.0;
const WIDEST: f32 = 480.0;
const ROOM_FOR_CHAT: f32 = 400.0;
const GRIP: f32 = 6.0;
const TITLE_GAP: f32 = 6.0;
const MARK_GAP: f32 = 6.0;
const DIRECT_GAP: f32 = 12.0;

pub(super) fn width(s: &State, window: f32) -> f32 {
    let wanted = s.resizing.unwrap_or(s.settings.sidebar_width);
    let most = (window - rail::WIDTH - ROOM_FOR_CHAT).clamp(NARROWEST, WIDEST);
    f32::from(wanted).clamp(NARROWEST, most)
}

pub(super) fn grip(s: &State, window: f32, p: &Palette) -> El {
    el().key("sidebar-grip")
        .w(GRIP)
        .h_full()
        .absolute(rail::WIDTH + width(s, window) - GRIP / 2.0, 0.0)
        .center()
        .cursor(Cursor::ResizeColumn)
        .role("separator")
        .label("Resize the channel list")
        .on_drag(move |s: &mut State, drag: &mut Drag, _tx: &mut Tx| {
            let most = (window - rail::WIDTH - ROOM_FOR_CHAT).clamp(NARROWEST, WIDEST);
            let width = (drag.window_point()[0] - rail::WIDTH).clamp(NARROWEST, most);
            s.resize_sidebar(drag, width);
        })
        .child(el().w(2.0).h_full().fill(if s.resizing.is_some() {
            p.accent
        } else {
            Color::TRANSPARENT
        }))
}

pub(super) fn view(s: &State, client: &ClientScreen, window: f32, p: &Palette) -> El {
    let width = width(s, window);
    col()
        .key("left")
        .w(rail::WIDTH + width)
        .h_full()
        .min_h(0.0)
        .child(
            row()
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .child(rail::view(client, &s.images, p))
                .child(channels(s, client, width, p)),
        )
        .child(
            col().key("dock").w_full().px(8.0).pb(8.0).child(
                col()
                    .key("user-panel")
                    .w_full()
                    .radius(10.0)
                    .clip_rounded(10.0)
                    .fill(p.dock)
                    .border(1.0, p.separator)
                    .children(super::voice_panel::view(s, p))
                    .child(user_panel(s, client, p).key("panel-line")),
            ),
        )
}

fn channels(s: &State, client: &ClientScreen, width: f32, p: &Palette) -> El {
    let snapshot = &client.snapshot;
    let mut channels = col()
        .key(crate::state::video::CHANNELS)
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .px(8.0)
        .pt(8.0)
        .pb(8.0)
        .gap(1.0)
        .scroll(ScrollSpec::default())
        .on_scroll_offset_state(|s: &mut State, at, tx| {
            s.keep_channels_place(at.offset[1]);
            tx.live_only();
        });
    if client.place == Place::Home {
        let has_friends = client.session.capabilities().relationships;
        channels = channels
            .children(has_friends.then(|| friends_entry(client, p)))
            .child(
                row()
                    .key("conversations-heading")
                    .w_full()
                    .h(34.0)
                    .px(10.0)
                    .pt(10.0)
                    .center_y()
                    .child(text("Direct messages").font(LABEL).color(p.muted).grow(1.0))
                    .child(
                        icon_button(
                            "new-conversation",
                            "New conversation",
                            &icons::PLUS,
                            24.0,
                            p,
                        )
                        .on_press(move |s: &mut State| {
                            if has_friends {
                                s.open_group();
                            } else {
                                s.find_someone();
                            }
                        }),
                    ),
            );
        if snapshot.channels.is_empty() {
            channels = channels.child(
                text(if has_friends {
                    "Conversations you start show up here."
                } else {
                    "Discord doesn't tell bots which DMs they already have. Press + to find someone by name. Once you open a DM, it stays here."
                })
                .font(SMALL)
                .color(p.faint)
                .wrap()
                .px(10.0),
            );
        }
    }
    let sorting = match client.place {
        Place::Guild(guild) => Sorting {
            allowed: client
                .session
                .cache()
                .guild_permissions(guild)
                .contains(Permissions::MANAGE_CHANNELS),
            over: client.manage.drop_on,
        },
        Place::Home => Sorting::default(),
    };
    channels = channels.children(
        snapshot
            .channels
            .iter()
            .map(|item| sortable(channel_row(s, item, width, p), item, sorting, p)),
    );
    col()
        .key("sidebar")
        .w(width)
        .h_full()
        .min_h(0.0)
        .border_sides([0.0, 0.0, 0.0, 1.0], p.separator)
        .child(header(client, p))
        .child(side_list(channels, p))
}

fn header(client: &ClientScreen, p: &Palette) -> El {
    let header = row()
        .key("sidebar-header")
        .w_full()
        .h(48.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.separator);
    let Place::Guild(guild) = client.place else {
        return header.px(8.0).child(
            row()
                .key("find-conversation")
                .w_full()
                .h(32.0)
                .px(10.0)
                .gap(8.0)
                .center_y()
                .radius(8.0)
                .fill(p.input)
                .hover(p.hover)
                .cursor(Cursor::Pointer)
                .role("button")
                .label("Find a conversation")
                .focusable(true)
                .on_press(|s: &mut State| s.toggle_switcher())
                .child(icon(&icons::SEARCH, 14.0).color(p.faint))
                .child(
                    text("Find a conversation")
                        .font(SMALL)
                        .color(p.faint)
                        .grow(1.0),
                ),
        );
    };
    header
        .px(16.0)
        .gap(8.0)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(format!("{} menu", client.snapshot.sidebar_title))
        .focusable(true)
        .on_press(move |s: &mut State| {
            s.open_context(
                ContextTarget::Guild(guild),
                Spot {
                    x: 72.0,
                    y: HEIGHT + 52.0,
                },
            );
        })
        .child(
            text(client.snapshot.sidebar_title.as_str())
                .font(NAME)
                .color(p.heading)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(icon(&icons::CHEVRON_DOWN, 18.0).color(p.muted))
}

fn friends_entry(client: &ClientScreen, p: &Palette) -> El {
    let selected = client.channel.is_none();
    let pending = client
        .snapshot
        .friends
        .iter()
        .filter(|friend| friend.kind == discidium_core::model::RelationshipKind::Incoming)
        .count();
    let ink = if selected { p.heading } else { p.muted };
    let mut entry = row()
        .key("friends-entry")
        .w_full()
        .h(42.0)
        .px(10.0)
        .gap(12.0)
        .center_y()
        .radius(8.0)
        .fill(if selected {
            p.selected
        } else {
            Color::TRANSPARENT
        })
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label("Friends")
        .focusable(true)
        .on_press(|s: &mut State| s.show_friends(None))
        .child(
            el().size(32.0, 24.0)
                .center()
                .child(icon(&icons::FRIENDS, 20.0).color(ink)),
        )
        .child(text("Friends").font(CHANNEL).color(ink).grow(1.0));
    if pending > 0 {
        entry = entry.child(badge(u32::try_from(pending).unwrap_or(u32::MAX), p));
    }
    entry
}

pub(super) const fn channel_icon(look: ChannelLook) -> &'static Icon {
    match look {
        ChannelLook::Text => &icons::HASH,
        ChannelLook::Announcement => &icons::ANNOUNCEMENT,
        ChannelLook::Forum => &icons::FORUM,
        ChannelLook::Voice => &icons::VOICE,
        ChannelLook::Thread => &icons::THREAD,
        ChannelLook::Category => &icons::CHEVRON_DOWN,
        ChannelLook::Person => &icons::PERSON,
        ChannelLook::Group => &icons::FRIENDS,
    }
}

#[derive(Clone, Copy, Default)]
struct Sorting {
    allowed: bool,
    over: Option<ChannelId>,
}

fn sortable(entry: El, item: &ChannelItem, sorting: Sorting, p: &Palette) -> El {
    if !sorting.allowed || item.look == ChannelLook::Thread {
        return entry;
    }
    let id = item.id;
    let entry = entry
        .drag_payload(id)
        .drag_preview_label(item.label.clone())
        .on_payload_drag_end(|s: &mut State, _outcome, _tx: &mut Tx| s.drag_over(None))
        .on_payload_hover(
            move |s: &mut State, hover: &rune::PayloadHover, _tx: &mut Tx| {
                let left = hover.phase() == rune::PayloadHoverPhase::Leave;
                s.drag_over((!left).then_some(id));
            },
        )
        .on_payload_drop_as(
            move |s: &mut State, dragged: &ChannelId, _at, _tx: &mut Tx| {
                s.move_channel(*dragged, id);
            },
        );
    if sorting.over == Some(id) {
        entry.child(el().h(2.0).radius(1.0).fill(p.accent).pin(
            Some(0.0),
            Some(0.0),
            Some(0.0),
            None,
        ))
    } else {
        entry
    }
}

fn category(item: &ChannelItem, p: &Palette) -> El {
    let id = item.id;
    row()
        .key(format!("channel-{id}"))
        .w_full()
        .h(34.0)
        .pt(10.0)
        .px(4.0)
        .gap(4.0)
        .center_y()
        .hover_group()
        .cursor(Cursor::Pointer)
        .role("button")
        .label(item.label.clone())
        .expanded(!item.collapsed)
        .focusable(true)
        .on_press(move |s: &mut State| s.toggle_category(id))
        .on_secondary_press(move |s: &mut State, press, _tx: &mut Tx| {
            s.open_context(ContextTarget::Channel(id), Spot::from(press));
        })
        .child(
            icon(
                if item.collapsed {
                    &icons::CHEVRON_RIGHT
                } else {
                    &icons::CHEVRON_DOWN
                },
                12.0,
            )
            .color(p.muted)
            .group_color(p.heading),
        )
        .child(
            text(item.label.as_str())
                .font(LABEL)
                .color(p.muted)
                .group_color(p.heading)
                .truncate(),
        )
}

fn dm_title_space(
    item: &ChannelItem,
    clock: bool,
    width: f32,
    devices: bool,
) -> (Option<&ServerTag>, f32) {
    const LIST: f32 = 17.0;
    const ROW: f32 = 18.0 + 32.0 + 2.0 * DIRECT_GAP + 22.0;
    const NAME: f32 = 24.0;
    let mentions = match item.mentions {
        0 => 0.0,
        1..=9 => 16.0 + MARK_GAP,
        10..=99 => 22.0 + MARK_GAP,
        _ => 29.0 + MARK_GAP,
    };

    let call = if item.call.is_some() {
        16.0 + MARK_GAP
    } else {
        0.0
    };
    let typing = if item.typing && !item.selected {
        13.0 + MARK_GAP
    } else {
        0.0
    };
    let clock = if clock { 45.0 + DIRECT_GAP } else { 0.0 };
    let room = width - LIST - ROW - NAME - TITLE_GAP - call - typing - mentions - clock;
    let Some(tag) = item.tag.as_ref().filter(|_| width >= 220.0) else {
        return (None, room);
    };
    let badge = if tag.badge.is_some() { 15.0 } else { 0.0 };
    let with_tag = room - (8.0 + badge + 9.0 * tag.text.chars().count() as f32 + TITLE_GAP);
    let needed = if devices {
        minimum_device_room(&item.platforms)
    } else {
        0.0
    };
    if needed > 0.0 && with_tag < needed {
        (None, room)
    } else {
        (Some(tag), with_tag)
    }
}

fn channel_row(s: &State, item: &ChannelItem, width: f32, p: &Palette) -> El {
    let images = &s.images;
    let id = item.id;
    let joinable = item.joinable;
    if item.look == ChannelLook::Category {
        return category(item, p);
    }
    let direct = matches!(item.look, ChannelLook::Person | ChannelLook::Group);
    let unread = item.unread && !item.muted;
    let ink = if item.selected || unread {
        p.heading
    } else if item.muted {
        p.faint.alpha(0.7)
    } else {
        p.muted
    };
    let leading = if direct {
        let image = item.avatar.as_deref().and_then(|url| images.get(url));
        face(
            &Face {
                initials: &crate::format::initials(&item.label),
                seed: item.seed,
                image,
                status: item.status,
            },
            32.0,
            p.rail,
            p,
        )
    } else {
        let mut glyph = el().size(20.0, 20.0).center().child(
            icon(channel_icon(item.look), 18.0).color(if item.muted { ink } else { p.faint }),
        );
        if item.private && item.look != ChannelLook::Thread {
            glyph = glyph.child(
                el().size(11.0, 11.0)
                    .radius(3.0)
                    .center()
                    .fill(p.rail)
                    .absolute(11.0, 0.0)
                    .child(icon(&icons::LOCK, 9.0).color(p.muted)),
            );
        }
        glyph
    };
    let label = text(item.label.as_str())
        .font(if unread { CHANNEL_UNREAD } else { CHANNEL })
        .color(ink)
        .truncate();
    let in_call = s.call_here().is_some_and(|call| call.channel == id);
    let (tag, room) = if direct {
        dm_title_space(item, in_call, width, s.settings.platform_indicators)
    } else {
        (item.tag.as_ref(), f32::INFINITY)
    };
    let title = row()
        .w_full()
        .gap(TITLE_GAP)
        .center_y()
        .child(label.shrink().min_w(0.0))
        .children(platform_badges_within(
            s.settings.platform_indicators,
            &item.platforms,
            room,
            p,
        ))
        .children(tag.map(|tag| server_tag(tag, images, p)));
    let detail = item.detail.as_ref().map(|detail| {
        text(detail.as_str())
            .font(TIME)
            .color(p.faint)
            .truncate()
            .shrink()
            .min_w(0.0)
    });
    let names = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(title)
        .children(detail);
    let mut entry = row()
        .key(format!("channel-{id}"))
        .w_full()
        .h(if direct { 44.0 } else { 34.0 })
        .pl(if item.look == ChannelLook::Thread {
            30.0
        } else {
            10.0
        })
        .pr(8.0)
        .gap(if direct { DIRECT_GAP } else { 8.0 })
        .center_y()
        .radius(8.0)
        .hover_group()
        .fill(if item.selected {
            p.selected
        } else {
            Color::TRANSPARENT
        })
        .role("button")
        .label(item.label.clone())
        .child(leading)
        .child(names);
    if unread && !item.selected {
        entry = entry.child(el().size(4.0, 8.0).radius(2.0).fill(p.heading).pin(
            Some(-10.0),
            Some(if direct { 18.0 } else { 13.0 }),
            None,
            None,
        ));
    }
    let mut marks = Vec::new();
    if let Some(call) = &item.call {
        marks.push(call_mark(call, p));
    }
    if item.typing && !item.selected {
        marks.push(icon(&icons::PENCIL, 13.0).color(p.muted));
    }
    if item.mentions > 0 {
        marks.push(badge(item.mentions, p));
    }
    if direct {
        marks.push(
            icon_button(format!("close-dm-{id}"), "Close", &icons::CLOSE, 22.0, p)
                .group_opacity(0.0, 1.0)
                .focusable(false)
                .on_press(move |s: &mut State| s.close_dm(id)),
        );
    }
    entry = if direct {
        entry.child(row().gap(MARK_GAP).center_y().children(marks))
    } else {
        entry.children(marks)
    };
    entry = entry.on_secondary_press(move |s: &mut State, press, _tx: &mut Tx| {
        s.open_context(ContextTarget::Channel(id), Spot::from(press));
    });
    let mut facts = Vec::new();
    if in_call {
        facts.push(super::voice_panel::clock(s, p.online_text));
    }
    if let Some(most) = item.capacity {
        facts.push(
            text(format!("{}/{most}", item.voice.len()))
                .font(TIME)
                .color(p.faint),
        );
    }
    let chat = item.joinable.then(|| {
        icon_button(format!("chat-{id}"), "Open chat", &icons::CHAT, 22.0, p)
            .group_opacity(0.0, 1.0)
            .focusable(false)
            .on_press(move |s: &mut State| s.open_chat(id))
    });
    if facts.is_empty() {
        entry = entry.children(chat);
    } else {
        let facts = row().gap(6.0).center_y().children(facts);
        let facts = if chat.is_some() {
            facts.min_w(22.0).justify_end().group_opacity(1.0, 0.0)
        } else {
            facts
        };
        entry = entry.child(
            row()
                .key("facts")
                .child(facts)
                .children(chat.map(|chat| chat.pin(None, Some(-3.0), Some(0.0), None))),
        );
    }
    if item.openable {
        entry = entry
            .hover(p.hover)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                if joinable {
                    s.press_voice_channel(id, tx.press_clicks());
                } else {
                    s.select_channel(id);
                }
            });
    }
    if item.openable && !item.selected && item.look != ChannelLook::Voice {
        entry = super::prefetch(entry, super::Destination::Chat(id));
    }
    if item.voice.is_empty() {
        return entry;
    }
    col()
        .key(format!("voice-{id}"))
        .w_full()
        .pb(4.0)
        .child(entry)
        .children(item.voice.iter().map(|user| {
            let talking = s.voice.talking.contains(&user.id);
            let watchable = s.can_watch(item.into(), user) && !s.is_watching(user.id);
            voice_row(id, user, (talking, watchable), images, p)
        }))
}

fn call_mark(call: &CallMark, p: &Palette) -> El {
    let label = match (call.ringing_me, call.people) {
        (true, _) => "Calling you".to_owned(),
        (false, 1) => "Call going on, 1 person".to_owned(),
        (false, people) => format!("Call going on, {people} people"),
    };
    el().size(16.0, 16.0)
        .center()
        .role("img")
        .label(label.clone())
        .help(label)
        .child(icon(&icons::PHONE, 14.0).color(p.online))
}

fn voice_row(
    channel: ChannelId,
    user: &VoiceUser,
    (talking, watchable): (bool, bool),
    images: &Images,
    p: &Palette,
) -> El {
    let id = user.id;
    let image = user.avatar.as_deref().and_then(|url| images.get(url));
    let mut line = row()
        .key(format!("voice-{channel}-{id}"))
        .w_full()
        .h(30.0)
        .pl(38.0)
        .pr(8.0)
        .gap(8.0)
        .center_y()
        .radius(8.0)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(user.name.clone())
        .on_press(move |s: &mut State, tx: &mut Tx| s.open_profile(id, Pressed::of(tx)))
        .on_secondary_press(move |s: &mut State, press, _tx: &mut Tx| {
            s.open_member_menu(id, Spot::from(press));
        })
        .child(talking_ring(
            avatar(&user.initials, id.get(), 20.0, image),
            20.0,
            talking,
            p,
        ))
        .child(
            text(user.name.as_str())
                .font(SMALL_STRONG)
                .color(p.muted)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
    if user.streaming {
        let live = tag("LIVE", p.danger);
        line = line.child(if watchable {
            let label = format!("Watch {}'s stream", user.name);
            live.key(format!("live-{id}"))
                .hover(p.selected)
                .cursor(Cursor::Pointer)
                .role("button")
                .label(label.clone())
                .help(label)
                .focusable(true)
                .on_press(move |s: &mut State| s.watch_stream(channel, id))
        } else {
            live
        });
    }
    if user.muted {
        line = line.child(icon(&icons::MUTED, 14.0).color(p.faint));
    }
    if user.deafened {
        line = line.child(icon(&icons::DEAFENED, 14.0).color(p.faint));
    }
    line
}

pub(super) fn own_activity(s: &State, client: &ClientScreen) -> Option<String> {
    match s.games.playing() {
        Some((game, _)) if s.settings.share_games => Some(format!("Playing {}", game.name)),
        Some(_) | None => client.snapshot.custom_status.clone(),
    }
}

fn user_panel(s: &State, client: &ClientScreen, p: &Palette) -> El {
    let (name, initials, seed) = client.snapshot.me.as_ref().map_or_else(
        || ("Connecting".to_owned(), String::new(), 0),
        |me| (me.name.clone(), me.initials.clone(), me.id.get()),
    );
    let status = client.session.presence().status;
    let detail = match &client.connection {
        ConnectionState::Connecting => "Connecting".to_owned(),
        ConnectionState::Connected => own_activity(s, client)
            .unwrap_or_else(|| crate::format::status_label(status).to_owned()),
        ConnectionState::Reconnecting { .. } => "Reconnecting".to_owned(),
        ConnectionState::Failed { reason } => reason.clone(),
    };
    let image = client
        .snapshot
        .me
        .as_ref()
        .and_then(|me| me.avatar.as_deref())
        .and_then(|url| s.images.get(url));
    let me = row()
        .key("status-picker")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(42.0)
        .px(4.0)
        .gap(8.0)
        .center_y()
        .radius(8.0)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label("Your account")
        .focusable(true)
        .on_press(|s: &mut State| s.toggle_user_card())
        .child(face(
            &Face {
                initials: &initials,
                seed,
                image,
                status: Some(status),
            },
            32.0,
            p.dock,
            p,
        ))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(text(name).font(SMALL_STRONG).color(p.heading).truncate())
                .child(
                    text(detail)
                        .key("connection")
                        .font(TIME)
                        .color(p.muted)
                        .truncate(),
                ),
        );
    let pinned = s.call_screen.ping == Popover::Open;
    let sharing = s.settings.share_games;
    let game = icon_button(
        "game-activity",
        if sharing {
            "Sharing your game activity"
        } else {
            "Not sharing your game activity"
        },
        if sharing {
            &icons::CONSOLE
        } else {
            &icons::CONSOLE_OFF
        },
        TOOL,
        p,
    )
    .role("switch")
    .checked(sharing)
    .on_press(|s: &mut State| {
        s.change_settings(|settings| settings.share_games = !settings.share_games)
    });
    row()
        .w_full()
        .h(PANEL)
        .px(6.0)
        .gap(2.0)
        .center_y()
        .child(me)
        .children(s.settings.game_button.then_some(game))
        .child(super::call::microphone(s, Spotted::Panel, TOOL, p).modal_exempt(pinned))
        .child(super::call::headphones(s, Spotted::Panel, TOOL, p).modal_exempt(pinned))
        .child(
            icon_button("open-settings", "Settings", &icons::SETTINGS, TOOL, p)
                .on_press(|s: &mut State| s.show_settings(Some(SettingsPage::Account))),
        )
}
