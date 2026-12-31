use discidium_core::{RailDrop, RailKey};
use rune::image::Image;
use rune::{Color, Cursor, El, ScrollSpec, Side, Tx, col, el, icon, memo, row, text};

use super::controls::side_list;
use super::{avatar, avatar_color, badge};
use crate::icons;
use crate::images::Images;
use crate::palette::{BADGE, LABEL, Palette};
use crate::snapshot::{DirectItem, FolderItem, GuildItem, RailItem};
use crate::state::{ClientScreen, ContextTarget, Spot, State};

mod drag;

use drag::Position;

const SCROLL: &str = "rail-scroll";
pub(super) const WIDTH: f32 = 72.0;
const SLOT: f32 = 44.0;
const GAP: f32 = 8.0;
const RADIUS: f32 = 13.0;

struct Item<'a> {
    key: String,
    movable: Option<RailKey>,
    label: &'a str,
    face: El,
    fill: Color,
    context: Option<ContextTarget>,
    selected: bool,
    unread: bool,
    mentions: u32,
}

fn item(item: Item<'_>, p: &Palette, press: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    let marker = if item.selected {
        Some(36.0)
    } else if item.unread {
        Some(8.0)
    } else {
        None
    };
    let slot_key = format!("slot-{}", item.key);
    let mut button = el()
        .key(item.key)
        .size(SLOT, SLOT)
        .radius(RADIUS)
        .fill(item.fill)
        .hover(p.hover)
        .center()
        .cursor(Cursor::Pointer)
        .role("button")
        .label(item.label.to_owned())
        .help(item.label.to_owned())
        .help_side(Side::Right)
        .help_delay(0.1)
        .focusable(true)
        .on_press(press)
        .child(item.face);
    if let Some(source) = item.movable {
        button = drag::source(button, source);
    }
    if let Some(target) = item.context {
        button = button.on_secondary_press(move |s: &mut State, press, _tx: &mut Tx| {
            s.open_context(target, Spot::from(press));
        });
    }
    let mut slot = row()
        .key(slot_key)
        .w(WIDTH)
        .h(SLOT)
        .center()
        .hover_group()
        .child(button);
    slot = slot.child(match marker {
        Some(height) => el()
            .size(4.0, height)
            .radius(2.0)
            .fill(p.heading)
            .absolute(-1.0, (SLOT - height) / 2.0),
        None => el()
            .size(4.0, 18.0)
            .radius(2.0)
            .fill(p.heading)
            .group_opacity(0.0, 1.0)
            .absolute(-1.0, (SLOT - 18.0) / 2.0),
    });
    if item.mentions > 0 {
        slot = slot.child(
            el().radius(11.0)
                .padding(3.0)
                .fill(p.rail)
                .child(badge(item.mentions, p))
                .pin(None, None, Some(8.0), Some(-6.0)),
        );
    }
    slot
}

fn key(target: RailKey) -> String {
    match target {
        RailKey::Guild(id) => format!("guild-{id}"),
        RailKey::Folder(id) => format!("folder-{id}"),
    }
}

fn track(slot: El, target: RailKey) -> El {
    slot.on_visible(move |s: &mut State, visible, tx| {
        let before = s.client().map(pills);
        s.rail_item_seen(target, visible);
        if before == s.client().map(pills) {
            tx.live_only();
        }
    })
}

pub(super) fn guild_face(
    guild: &GuildItem,
    image: Option<&Image>,
    (size, radius): (f32, f32),
    fill: Color,
    p: &Palette,
) -> El {
    if let Some(image) = image {
        return el().size(size, size).radius(radius).pixels(image.pixels());
    }
    let initials = if size < SLOT {
        guild.initials.chars().take(1).collect()
    } else {
        guild.initials.clone()
    };
    el().size(size, size)
        .radius(radius)
        .fill(fill)
        .center()
        .child(
            text(initials)
                .font(if size < SLOT { BADGE } else { LABEL })
                .color(p.heading),
        )
}

fn guild(
    guild: &GuildItem,
    position: Position,
    preview: Option<RailDrop>,
    images: &Images,
    p: &Palette,
) -> El {
    let id = guild.id;
    let image = guild.icon.as_deref().and_then(|url| images.get(url));
    let slot = item(
        Item {
            key: key(RailKey::Guild(id)),
            movable: Some(RailKey::Guild(id)),
            label: &guild.name,
            face: guild_face(
                guild,
                image,
                (SLOT, RADIUS),
                if guild.selected { p.accent } else { p.card },
                p,
            ),
            fill: Color::TRANSPARENT,
            context: Some(ContextTarget::Guild(id)),
            selected: guild.selected,
            unread: guild.unread && !guild.muted,
            mentions: guild.mentions,
        },
        p,
        move |s: &mut State, _tx: &mut Tx| s.select_guild(id),
    );
    let slot = track(slot, RailKey::Guild(id));
    let slot = drag::target(slot, RailKey::Guild(id), position, preview, p);
    if guild.selected {
        slot
    } else {
        super::prefetch(slot, super::Destination::Server(id))
    }
}

fn folder(
    folder: &FolderItem,
    open: bool,
    preview: Option<RailDrop>,
    images: &Images,
    p: &Palette,
) -> El {
    let id = folder.id;
    let color = folder
        .color
        .and_then(super::discord_color)
        .unwrap_or(p.accent);
    let face = if open {
        icon(&icons::FOLDER, 22.0).color(color)
    } else {
        let mut minis = folder.guilds.iter().take(4).map(|guild| {
            let image = guild.icon.as_deref().and_then(|url| images.get(url));
            guild_face(
                guild,
                image,
                (16.0, 5.0),
                avatar_color(guild.id.get()).mix(p.rail, 0.4),
                p,
            )
        });
        let top: Vec<El> = minis.by_ref().take(2).collect();
        let bottom: Vec<El> = minis.collect();
        col()
            .gap(3.0)
            .child(row().gap(3.0).children(top))
            .children((!bottom.is_empty()).then(|| row().gap(3.0).children(bottom)))
    };
    let header = item(
        Item {
            key: key(RailKey::Folder(id)),
            movable: Some(RailKey::Folder(id)),
            label: &folder.name,
            face,
            fill: color.mix(p.rail, 0.78),
            context: None,
            selected: !open && folder.selected,
            unread: !open && folder.unread,
            mentions: if open { 0 } else { folder.mentions },
        },
        p,
        move |s: &mut State, _tx: &mut Tx| s.toggle_folder(id),
    );
    let header = track(header, RailKey::Folder(id));
    let Some(first) = folder.guilds.first().filter(|_| open) else {
        return drag::target(header, RailKey::Folder(id), Position::Top, preview, p);
    };
    let header = drag::target(
        header,
        RailKey::Folder(id),
        Position::Open {
            first: RailKey::Guild(first.id),
        },
        preview,
        p,
    );
    let count = f32::from(u16::try_from(folder.guilds.len()).unwrap_or(u16::MAX));
    col()
        .key(format!("folder-open-{id}"))
        .w(WIDTH)
        .gap(GAP)
        .child(
            el().size(SLOT + 8.0, SLOT + count * (SLOT + GAP) + 8.0)
                .radius(RADIUS + 4.0)
                .fill(p.dock_lit)
                .absolute((WIDTH - SLOT - 8.0) / 2.0, -4.0),
        )
        .child(header)
        .children(folder.guilds.iter().enumerate().map(|(index, item)| {
            let position = Position::Inside {
                folder: id,
                last: index + 1 == folder.guilds.len(),
            };
            guild(item, position, preview, images, p)
        }))
}

fn direct(item_: &DirectItem, images: &Images, p: &Palette) -> El {
    let id = item_.id;
    let image = item_.avatar.as_deref().and_then(|url| images.get(url));
    let slot = item(
        Item {
            movable: None,
            key: format!("direct-{id}"),
            label: &item_.name,
            face: avatar(&item_.initials, item_.seed, SLOT, image),
            fill: Color::TRANSPARENT,
            context: None,
            selected: false,
            unread: true,
            mentions: item_.mentions,
        },
        p,
        move |s: &mut State, _tx: &mut Tx| s.open_direct(id),
    );
    super::prefetch(slot, super::Destination::Chat(id))
}

#[derive(Clone, Copy)]
enum Edge {
    Top,
    Bottom,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Pill {
    target: RailKey,
    mentions: bool,
}

fn pills(client: &ClientScreen) -> [Option<Pill>; 2] {
    let mut visible = false;
    let mut above: Option<Pill> = None;
    let mut below: Option<Pill> = None;
    let mut visit = |target, unread, mentions| {
        if client.rail_seen.contains(&target) {
            visible = true;
            below = None;
        } else if unread || mentions {
            if visible {
                below.get_or_insert(Pill { target, mentions }).mentions |= mentions;
            } else {
                above = Some(Pill {
                    target,
                    mentions: mentions || above.is_some_and(|p| p.mentions),
                });
            }
        }
    };
    for entry in &client.snapshot.rail {
        let guilds = match entry {
            RailItem::Guild(guild) => std::slice::from_ref(guild),
            RailItem::Folder(folder) => {
                let open = client.open_folders.contains(&folder.id);
                visit(
                    RailKey::Folder(folder.id),
                    !open && folder.unread,
                    !open && folder.mentions > 0,
                );
                if !open {
                    continue;
                }
                &folder.guilds[..]
            }
        };
        for guild in guilds {
            visit(
                RailKey::Guild(guild.id),
                guild.unread && !guild.muted,
                guild.mentions > 0,
            );
        }
    }
    if visible {
        [above, below]
    } else {
        [None, None]
    }
}

fn new_pill(edge: Edge, pill: Option<Pill>, p: &Palette) -> Option<El> {
    let Pill { target, mentions } = pill?;
    let target = key(target);
    let (key, label, top, bottom) = match edge {
        Edge::Top => ("new-above", "Go to unread servers above", Some(8.0), None),
        Edge::Bottom => ("new-below", "Go to unread servers below", None, Some(8.0)),
    };
    Some(
        row()
            .key(key)
            .size(48.0, 24.0)
            .radius(12.0)
            .center()
            .fill(if mentions { p.danger } else { p.accent })
            .shadow(4.0, 14.0, p.shadow)
            .cursor(Cursor::Pointer)
            .role("button")
            .label(label)
            .focusable(true)
            .on_press(move |_s: &mut State, tx: &mut Tx| {
                tx.scroll_center_in(SCROLL, target.clone());
            })
            .child(text("New").font(BADGE).color(Color::WHITE))
            .pin(Some((WIDTH - 48.0) / 2.0), top, None, bottom),
    )
}

pub fn view(client: &ClientScreen, images: &Images, p: &Palette) -> El {
    let snapshot = &client.snapshot;
    let markers = pills(client);
    let version = (
        client.session.id(),
        snapshot.home_selected,
        &snapshot.direct,
        &snapshot.rail,
        &client.open_folders,
        client.rail_drop,
        markers,
        images.revision(),
    );
    memo("rail", version, || build(client, images, markers, p))
}

fn build(
    client: &ClientScreen,
    images: &Images,
    [above, below]: [Option<Pill>; 2],
    p: &Palette,
) -> El {
    let snapshot = &client.snapshot;
    let home = item(
        Item {
            movable: None,
            key: "home".to_owned(),
            label: "Direct messages",
            face: icon(&icons::CHAT, 22.0).color(if snapshot.home_selected {
                Color::WHITE
            } else {
                p.text
            }),
            fill: if snapshot.home_selected {
                p.accent
            } else {
                p.card
            },
            context: None,
            selected: snapshot.home_selected,
            unread: false,
            mentions: 0,
        },
        p,
        |s: &mut State, _tx: &mut Tx| s.select_home(),
    );
    let entries = snapshot.rail.iter().map(|entry| match entry {
        RailItem::Guild(item) => guild(item, Position::Top, client.rail_drop, images, p),
        RailItem::Folder(item) => folder(
            item,
            client.open_folders.contains(&item.id),
            client.rail_drop,
            images,
            p,
        ),
    });
    col()
        .key("rail")
        .w(WIDTH)
        .h_full()
        .min_h(0.0)
        .fill(p.rail)
        .child(side_list(
            col()
                .key(SCROLL)
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .pt(4.0)
                .pb(10.0)
                .gap(GAP)
                .items_center()
                .scroll(ScrollSpec::default())
                .child(home)
                .children(snapshot.direct.iter().map(|item| direct(item, images, p)))
                .child(el().size(32.0, 1.0).fill(p.outline))
                .children(entries)
                .children(client.session.capabilities().join_by_invite.then(|| {
                    item(
                        Item {
                            movable: None,
                            key: "add-server".to_owned(),
                            label: "Add a server",
                            face: icon(&icons::PLUS, 20.0).color(p.online),
                            fill: p.card,
                            context: None,
                            selected: false,
                            unread: false,
                            mentions: 0,
                        },
                        p,
                        |s: &mut State, _tx: &mut Tx| s.open_join(),
                    )
                })),
            p,
        ))
        .children(new_pill(Edge::Top, above, p))
        .children(new_pill(Edge::Bottom, below, p))
}
