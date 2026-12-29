use discidium_core::model::GuildId;
use rune::image::Image;
use rune::{Color, Cursor, El, ScrollSpec, Side, Tx, col, el, icon, row, text};

use super::controls::side_list;
use super::{avatar, avatar_color, badge};
use crate::icons;
use crate::images::Images;
use crate::palette::{BADGE, LABEL, Palette};
use crate::snapshot::{DirectItem, FolderItem, GuildItem, RailItem};
use crate::state::{ClientScreen, ContextTarget, Spot, State};

const SCROLL: &str = "rail-scroll";
pub(super) const WIDTH: f32 = 72.0;
const SLOT: f32 = 44.0;
const GAP: f32 = 8.0;
const RADIUS: f32 = 13.0;

struct Item<'a> {
    key: String,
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
    let key = item.key.clone();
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
    if let Some(target) = item.context {
        button = button.on_secondary_press(move |s: &mut State, press, _tx: &mut Tx| {
            s.open_context(target, Spot::from(press));
        });
    }
    let mut slot = row()
        .key(format!("slot-{key}"))
        .w(WIDTH)
        .h(SLOT)
        .center()
        .hover_group()
        .on_visible(move |s: &mut State, visible, _tx| s.rail_item_seen(&key, visible))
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

pub fn guild_key(guild: GuildId) -> String {
    format!("guild-{guild}")
}

fn folder_key(folder: &FolderItem) -> String {
    format!("folder-{}", folder.id)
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

fn guild(guild: &GuildItem, images: &Images, p: &Palette) -> El {
    let id = guild.id;
    let image = guild.icon.as_deref().and_then(|url| images.get(url));
    let slot = item(
        Item {
            key: guild_key(guild.id),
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
    if guild.selected {
        slot
    } else {
        super::prefetch(slot, super::Destination::Server(id))
    }
}

fn folder(folder: &FolderItem, open: bool, images: &Images, p: &Palette) -> El {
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
            key: folder_key(folder),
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
    if !open {
        return header;
    }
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
        .children(folder.guilds.iter().map(|item| guild(item, images, p)))
}

fn direct(item_: &DirectItem, images: &Images, p: &Palette) -> El {
    let id = item_.id;
    let image = item_.avatar.as_deref().and_then(|url| images.get(url));
    let slot = item(
        Item {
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

struct Waiting {
    key: String,
    unread: bool,
    mentions: bool,
}

fn waiting(client: &ClientScreen) -> Vec<Waiting> {
    let server = |guild: &GuildItem| Waiting {
        key: guild_key(guild.id),
        unread: guild.unread && !guild.muted,
        mentions: guild.mentions > 0,
    };
    let mut found = Vec::new();
    for entry in &client.snapshot.rail {
        match entry {
            RailItem::Guild(guild) => found.push(server(guild)),
            RailItem::Folder(folder) => {
                let open = client.open_folders.contains(&folder.id);
                found.push(Waiting {
                    key: folder_key(folder),
                    unread: !open && folder.unread,
                    mentions: !open && folder.mentions > 0,
                });
                if open {
                    found.extend(folder.guilds.iter().map(server));
                }
            }
        }
    }
    found
}

fn new_pill(edge: Edge, hidden: &[Waiting], p: &Palette) -> Option<El> {
    let is_new = |item: &&Waiting| item.unread || item.mentions;
    let nearest = match edge {
        Edge::Top => hidden.iter().rev().find(is_new),
        Edge::Bottom => hidden.iter().find(is_new),
    }?;
    let mentions = hidden.iter().any(|item| item.mentions);
    let (key, label, top, bottom) = match edge {
        Edge::Top => ("new-above", "Go to unread servers above", Some(8.0), None),
        Edge::Bottom => ("new-below", "Go to unread servers below", None, Some(8.0)),
    };
    let target = nearest.key.clone();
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

fn new_pills(client: &ClientScreen, p: &Palette) -> Vec<El> {
    let items = waiting(client);
    let seen = |item: &Waiting| client.rail_seen.contains(&item.key);
    let (Some(first), Some(last)) = (items.iter().position(seen), items.iter().rposition(seen))
    else {
        return Vec::new();
    };
    let above = items.get(..first).unwrap_or_default();
    let below = items.get(last + 1..).unwrap_or_default();
    new_pill(Edge::Top, above, p)
        .into_iter()
        .chain(new_pill(Edge::Bottom, below, p))
        .collect()
}

pub fn view(client: &ClientScreen, images: &Images, p: &Palette) -> El {
    let snapshot = &client.snapshot;
    let home = item(
        Item {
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
        RailItem::Guild(item) => guild(item, images, p),
        RailItem::Folder(item) => folder(item, client.open_folders.contains(&item.id), images, p),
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
        .children(new_pills(client, p))
}
