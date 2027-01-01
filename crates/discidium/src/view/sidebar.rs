mod dock;
mod music;
pub(super) mod threads;

use std::hash::{DefaultHasher, Hash, Hasher};

use discidium_core::model::{ChannelId, Permissions, ServerTag};
use rune::{Color, Cursor, Drag, El, Icon, ScrollSpec, Tx, col, el, icon, row, text};

use super::controls::{
    Face, face, icon_button, minimum_device_room, name_badges, platform_badges_within, side_list,
    spinner, status_line, tag, talking_ring,
};
use super::title_bar::HEIGHT;
use super::{avatar, badge, rail};
use crate::icons;
use crate::images::Images;
use crate::palette::{CHANNEL, CHANNEL_UNREAD, LABEL, NAME, Palette, SMALL, SMALL_STRONG, TIME};
use crate::snapshot::{CallMark, ChannelItem, ChannelLook, Place, VoiceUser};
use crate::state::{ClientScreen, ContextTarget, Pressed, Spot, State};

pub(super) const PANEL: f32 = 56.0;

const NARROWEST: f32 = 180.0;
const WIDEST: f32 = 480.0;
pub(super) const ROOM_FOR_CHAT: f32 = 400.0;
const GRIP: f32 = 6.0;
const TITLE_GAP: f32 = 6.0;
const MARK_GAP: f32 = 6.0;
const DIRECT_GAP: f32 = 12.0;
const DIRECT_HEIGHT: f32 = 44.0;
const CLOSE_DM: f32 = 22.0;
const CHANNEL_GAP: f32 = 1.0;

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

pub(super) fn view(
    s: &State,
    client: &ClientScreen,
    window: f32,
    results: Option<El>,
    p: &Palette,
) -> El {
    let width = width(s, window);
    let list = row().w_full().grow(1.0).shrink().min_h(0.0);
    col()
        .key("left")
        .w(rail::WIDTH + width)
        .h_full()
        .min_h(0.0)
        .child(match results {
            Some(panel) => list.child(panel.w_full()),
            None => list
                .child(rail::view(client, &s.images, p))
                .child(channels(s, client, width, p)),
        })
        .child(dock::view(s, client, rail::WIDTH + width, p))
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
        .gap(CHANNEL_GAP)
        .scroll(ScrollSpec::default())
        .on_scroll_offset_state(|s: &mut State, at, tx| {
            s.keep_channels_place(at.offset[1]);
            tx.live_only();
        });
    if let Place::Guild(guild) = client.place {
        let sorting = Sorting {
            allowed: client
                .session
                .cache()
                .guild_permissions(guild)
                .contains(Permissions::MANAGE_CHANNELS),
            over: client.manage.drop_on,
        };
        channels = channels.children(snapshot.channels.iter().map(|item| {
            let entry = sortable(channel_row(s, item, width, p), item, sorting, p);
            threads::track(entry, item)
        }));
    } else {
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
        if snapshot.me.is_none() {
            channels = channels.child(
                row().w_full().py(12.0).center().child(
                    spinner(20.0, p)
                        .key("conversations-loading")
                        .label("Loading direct messages"),
                ),
            );
        } else if snapshot.channels.is_empty() {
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
        if !snapshot.channels.is_empty() {
            channels = channels.child(direct_rows(&snapshot.channels, width));
        }
    }
    col()
        .key("sidebar")
        .w(width)
        .h_full()
        .min_h(0.0)
        .border_sides([0.0, 0.0, 0.0, 1.0], p.separator)
        .child(header(client, p))
        .child(side_list(channels, p))
}

fn direct_rows(items: &[ChannelItem], width: f32) -> El {
    fn item_at(s: &State, index: usize) -> Option<&ChannelItem> {
        s.client()?.snapshot.channels.get(index)
    }

    let mut order = DefaultHasher::new();
    for item in items {
        item.id.hash(&mut order);
    }
    col()
        .key("direct-rows")
        .w_full()
        .gap(CHANNEL_GAP)
        .no_scroll_anchor()
        .virtual_rows(
            items.len(),
            DIRECT_HEIGHT,
            |s: &State, index| {
                item_at(s, index)
                    .map_or_else(
                        || format!("dm-row-{index}"),
                        |item| format!("channel-{}", item.id),
                    )
                    .into()
            },
            move |s, index| {
                item_at(s, index).map_or_else(
                    || el().h(DIRECT_HEIGHT),
                    |item| channel_row(s, item, width, super::palette()),
                )
            },
        )
        .virtual_rows_version(order.finish())
        .virtual_overscan(0.5, 0.25)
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
                .help_when_truncated(client.snapshot.sidebar_title.clone())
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

#[derive(Clone, Copy)]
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
                .truncate()
                .help_when_truncated(item.label.clone()),
        )
}

fn typing_beside_call(item: &ChannelItem) -> bool {
    item.typing && !item.selected && item.mentions > 0 && item.detail.is_some()
}

fn dm_title_space(
    item: &ChannelItem,
    in_call: bool,
    width: f32,
    devices: bool,
) -> (Option<&ServerTag>, f32) {
    const LIST: f32 = 17.0;
    const ROW: f32 = 18.0 + 32.0 + 2.0 * DIRECT_GAP;
    let mentions: f32 = match item.mentions {
        0 => 0.0,
        1..=9 => 16.0,
        10..=99 => 22.0,
        _ => 29.0,
    };
    let (name, marks) = if in_call {
        let typing = if typing_beside_call(item) {
            13.0 + DIRECT_GAP
        } else {
            0.0
        };
        (32.0, mentions.max(CLOSE_DM) + typing)
    } else {
        let mut marks = CLOSE_DM;
        if item.call.is_some() {
            marks += 16.0 + MARK_GAP;
        }
        if item.typing && !item.selected {
            marks += 13.0 + MARK_GAP;
        }
        if mentions > 0.0 {
            marks += mentions + MARK_GAP;
        }
        (24.0, marks)
    };
    let app = if item.bot {
        super::controls::APP_WIDTH + TITLE_GAP
    } else {
        0.0
    };
    let room = width - LIST - ROW - name - TITLE_GAP - marks - app;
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
    if with_tag < needed {
        (None, room)
    } else {
        (Some(tag), with_tag)
    }
}

fn dm_marks(id: ChannelId, marks: Vec<El>, in_call: bool, p: &Palette) -> El {
    let close = icon_button(
        format!("close-dm-{id}"),
        "Close",
        &icons::CLOSE,
        CLOSE_DM,
        p,
    )
    .group_opacity(0.0, 1.0)
    .focusable(false)
    .on_press(move |s: &mut State| s.close_dm(id));
    if !in_call || marks.is_empty() {
        return row().gap(MARK_GAP).center_y().children(marks).child(close);
    }
    let indicators = col()
        .min_w(CLOSE_DM)
        .h(DIRECT_HEIGHT)
        .center()
        .gap(2.0)
        .group_opacity(1.0, 0.0)
        .children(marks);
    let top = (DIRECT_HEIGHT - CLOSE_DM) / 2.0;
    row()
        .child(indicators)
        .child(close.pin(None, Some(top), Some(0.0), None))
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
        .truncate()
        .help_when_truncated(item.label.clone());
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
        .children(name_badges(
            item.bot,
            platform_badges_within(s.settings.platform_indicators, &item.platforms, room, p),
            tag,
            images,
            p,
        ));
    let detail = match &item.detail {
        Some(line) => Some(status_line(line, TIME, p.faint, p.online)),
        None if direct && in_call => Some(
            row()
                .gap(4.0)
                .center_y()
                .child(icon(&icons::PHONE, 14.0).color(p.online_text))
                .child(text("In call").font(TIME).color(p.online_text)),
        ),
        None => None,
    };
    let names = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(title)
        .children(detail);
    let mut entry = row()
        .key(format!("channel-{id}"))
        .w_full()
        .h(if direct { DIRECT_HEIGHT } else { 34.0 })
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
    if direct && in_call && item.detail.is_some() {
        marks.push(
            icon(&icons::PHONE, 16.0)
                .color(p.online_text)
                .role("img")
                .label("In call"),
        );
    } else if let Some(call) = item.call.as_ref().filter(|_| !in_call) {
        marks.push(call_mark(call, p));
    }
    if item.typing && !item.selected {
        let typing = icon(&icons::PENCIL, 13.0).color(p.muted);
        if direct && in_call && typing_beside_call(item) {
            entry = entry.child(typing);
        } else {
            marks.push(typing);
        }
    }
    if item.mentions > 0 {
        marks.push(badge(item.mentions, p));
    }
    entry = if direct {
        entry.child(dm_marks(id, marks, in_call, p))
    } else {
        entry.children(marks)
    };
    entry = entry.on_secondary_press(move |s: &mut State, press, _tx: &mut Tx| {
        s.open_context(ContextTarget::Channel(id), Spot::from(press));
    });
    let mut facts = Vec::new();
    if in_call && !direct {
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
                .help_when_truncated(user.name.clone())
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
