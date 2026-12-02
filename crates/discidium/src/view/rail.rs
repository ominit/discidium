use rune::image::Image;
use rune::{Color, Cursor, El, ScrollSpec, Tx, col, el, row, text};

use super::{avatar_color, badge};
use crate::images::Images;
use crate::palette::{BADGE, LABEL, Palette, TITLE};
use crate::snapshot::{FolderItem, GuildItem, RailItem};
use crate::state::{ClientScreen, ContextTarget, State};

const SLOT: f32 = 48.0;
const GAP: f32 = 8.0;

struct Item<'a> {
    key: String,
    label: &'a str,
    face: El,
    fill: Color,
    square: bool,
    context: Option<ContextTarget>,
    selected: bool,
    unread: bool,
    mentions: u32,
}

fn item(item: Item<'_>, p: &Palette, press: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    let marker = if item.selected {
        Some(40.0)
    } else if item.unread {
        Some(8.0)
    } else {
        None
    };
    let button = el()
        .key(item.key)
        .size(SLOT, SLOT)
        .radius(if item.selected || item.square {
            16.0
        } else {
            24.0
        })
        .fill(item.fill)
        .hover(p.hover)
        .center()
        .cursor(Cursor::Pointer)
        .role("button")
        .label(item.label.to_owned())
        .focusable(true)
        .on_press_tx(press)
        .child(item.face);
    let button = match item.context {
        Some(target) => button.on_secondary_press(move |s: &mut State, _press, _tx: &mut Tx| {
            s.open_context(target);
        }),
        None => button,
    };
    let mut slot = row().w(72.0).h(SLOT).center().child(button);
    if let Some(height) = marker {
        slot = slot.child(
            el().size(4.0, height)
                .radius(2.0)
                .fill(p.text)
                .absolute(0.0, (SLOT - height) / 2.0),
        );
    }
    if item.mentions > 0 {
        slot = slot.child(badge(item.mentions, p).absolute(44.0, 32.0));
    }
    slot
}

fn guild_face(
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
                .color(p.text),
        )
}

fn guild(guild: &GuildItem, images: &Images, p: &Palette) -> El {
    let id = guild.id;
    let radius = if guild.selected { 16.0 } else { 24.0 };
    let image = guild.icon.as_deref().and_then(|url| images.get(url));
    item(
        Item {
            key: format!("guild-{id}"),
            label: &guild.name,
            face: guild_face(
                guild,
                image,
                (SLOT, radius),
                if guild.selected {
                    p.accent
                } else {
                    avatar_color(id.get()).mix(p.sidebar, 0.6)
                },
                p,
            ),
            fill: Color::TRANSPARENT,
            square: false,
            context: Some(ContextTarget::Guild(id)),
            selected: guild.selected,
            unread: guild.unread,
            mentions: guild.mentions,
        },
        p,
        move |s: &mut State, _tx: &mut Tx| s.select_guild(id),
    )
}

fn folder_color(folder: &FolderItem, p: &Palette) -> Color {
    folder
        .color
        .and_then(super::discord_color)
        .unwrap_or(p.accent)
}

fn folder(folder: &FolderItem, open: bool, images: &Images, p: &Palette) -> El {
    let id = folder.id;
    let color = folder_color(folder, p);
    let face = if open {
        text("📁").font(LABEL).color(color)
    } else {
        let minis: Vec<El> = folder
            .guilds
            .iter()
            .take(4)
            .map(|guild| {
                let image = guild.icon.as_deref().and_then(|url| images.get(url));
                guild_face(
                    guild,
                    image,
                    (18.0, 9.0),
                    avatar_color(guild.id.get()).mix(p.sidebar, 0.6),
                    p,
                )
            })
            .collect();
        let mut minis = minis.into_iter();
        col()
            .gap(4.0)
            .child(
                row()
                    .gap(4.0)
                    .children(minis.by_ref().take(2).collect::<Vec<_>>()),
            )
            .child(row().gap(4.0).children(minis))
    };
    let header = item(
        Item {
            key: format!("folder-{id}"),
            label: &folder.name,
            face,
            fill: if open {
                Color::TRANSPARENT
            } else {
                color.mix(p.rail, 0.6)
            },
            square: true,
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
        .w(72.0)
        .gap(GAP)
        .child(
            el().size(SLOT, SLOT + count * (SLOT + GAP))
                .radius(24.0)
                .fill(color.mix(p.rail, 0.85))
                .absolute(12.0, 0.0),
        )
        .child(header)
        .children(folder.guilds.iter().map(|item| guild(item, images, p)))
}

pub fn view(client: &ClientScreen, images: &Images, p: &Palette) -> El {
    let snapshot = &client.snapshot;
    let home = item(
        Item {
            key: "home".to_owned(),
            label: "Direct messages",
            face: text("DM").font(LABEL).color(p.text),
            fill: if snapshot.home_selected {
                p.accent
            } else {
                p.sidebar
            },
            square: false,
            context: None,
            selected: snapshot.home_selected,
            unread: false,
            mentions: snapshot.home_mentions,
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
        .w(72.0)
        .h_full()
        .min_h(0.0)
        .fill(p.rail)
        .child(
            col()
                .key("rail-scroll")
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .py(12.0)
                .gap(GAP)
                .items_center()
                .scroll(ScrollSpec::default())
                .child(home)
                .child(el().size(32.0, 2.0).radius(1.0).fill(p.sidebar))
                .children(entries)
                .children(client.session.capabilities().join_by_invite.then(|| {
                    item(
                        Item {
                            key: "add-server".to_owned(),
                            label: "Join a server",
                            face: text("+").font(TITLE).color(p.online),
                            fill: p.sidebar,
                            square: false,
                            context: None,
                            selected: false,
                            unread: false,
                            mentions: 0,
                        },
                        p,
                        |s: &mut State, _tx: &mut Tx| s.open_join(),
                    )
                })),
        )
}
