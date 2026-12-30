use std::borrow::Cow;

use discidium_core::MemberCounts;
use discidium_core::model::{ChannelId, Status};
use rune::{Cursor, El, GrowthSpec, ScrollSpec, Tx, col, el, icon, row, text};

use super::controls::{self, Face, face, name_badges};
use super::palette;
use crate::icons;
use crate::images::{AVATAR_PT, Images};
use crate::palette::{CHANNEL, Palette, SMALL, SMALL_STRONG, TIME};
use crate::settings::Settings;
use crate::snapshot::MemberRow;
use crate::state::{ClientScreen, SidePanel, Spot, State};

pub(super) const PANEL: &str = "members";
const LIST: &str = "member-rows";
const ROW: f32 = 45.0;

pub(super) fn narrow(width: f32) -> bool {
    width < 640.0
}

pub(super) fn shown(s: &State, client: &ClientScreen, width: f32) -> bool {
    client.snapshot.members.count() > 0
        && if narrow(width) {
            matches!(client.panel, Some(SidePanel::Members))
        } else {
            matches!(client.panel, None | Some(SidePanel::Members)) && s.settings.show_members
        }
}

fn loading(index: usize, p: &Palette) -> El {
    let width = [96.0, 128.0, 80.0, 112.0]
        .get(index % 4)
        .copied()
        .unwrap_or(96.0);
    row()
        .w_full()
        .h(ROW)
        .px(8.0)
        .gap(12.0)
        .center_y()
        .child(el().size(32.0, 32.0).radius(16.0).fill(p.selected))
        .child(el().size(width, 12.0).radius(6.0).fill(p.selected))
}

fn member(member: &MemberRow, settings: &Settings, images: &Images, p: &Palette) -> El {
    let (id, name, initials, status, platforms, avatar, color, tag, activity, owner, bot) =
        match member {
            MemberRow::Note(note) => {
                return row()
                    .w_full()
                    .pt(16.0)
                    .px(8.0)
                    .child(text(*note).font(SMALL).color(p.muted).wrap());
            }
            MemberRow::Group { label, color, .. } => {
                let color = color
                    .filter(|_| settings.role_colors)
                    .and_then(super::discord_color)
                    .unwrap_or(p.muted);
                return row().w_full().pt(16.0).pb(4.0).px(8.0).child(
                    text(label.as_str())
                        .font(SMALL_STRONG)
                        .color(color)
                        .truncate(),
                );
            }
            MemberRow::Member {
                id,
                name,
                initials,
                status,
                platforms,
                avatar,
                color,
                tag,
                activity,
                owner,
                bot,
            } => (
                *id, name, initials, *status, platforms, avatar, *color, tag, activity, *owner,
                *bot,
            ),
        };
    let offline = matches!(status, Status::Offline | Status::Invisible);
    let mut heading = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(
            text(name.as_str())
                .font(CHANNEL)
                .color(color.and_then(super::discord_color).unwrap_or(p.text))
                .truncate()
                .shrink()
                .min_w(0.0),
        )
        .children(name_badges(
            bot,
            controls::platform_badges(settings.platform_indicators, platforms, p),
            tag.as_ref(),
            images,
            p,
        ));
    if owner {
        heading = heading.child(icon(&icons::CROWN, 13.0).color(p.idle).help("Server owner"));
    }
    let pictures: Vec<String> = avatar
        .iter()
        .cloned()
        .chain(tag.as_ref().and_then(|tag| tag.badge.clone()))
        .collect();
    super::prefetch(row(), super::Destination::Profile(id))
        .on_visible(move |s: &mut State, visible, tx| {
            tx.live_only();
            if visible {
                for url in &pictures {
                    s.images.request(url, AVATAR_PT);
                }
            }
        })
        .w_full()
        .h(44.0)
        .px(8.0)
        .gap(12.0)
        .center_y()
        .radius(8.0)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(name.clone())
        .on_press(move |s: &mut State, tx: &mut Tx| s.open_member(id, tx))
        .on_secondary_press(move |s: &mut State, press, _tx: &mut Tx| {
            s.open_member_menu(id, Spot::from(press));
        })
        .opacity(if offline { 0.4 } else { 1.0 })
        .child(face(
            &Face {
                initials,
                seed: id.get(),
                image: avatar.as_deref().and_then(|url| images.get(url)),
                status: (!offline).then_some(status),
            },
            32.0,
            p.chat,
            p,
        ))
        .child(
            col().grow(1.0).shrink().min_w(0.0).child(heading).children(
                activity
                    .as_ref()
                    .filter(|_| !offline)
                    .map(|activity| controls::status_line(activity, TIME, p.muted, p.online)),
            ),
        )
}

fn count(label: &str, count: u32, dot: El, p: &Palette) -> El {
    let label = format!("{count} {label}");
    row()
        .gap(6.0)
        .center_y()
        .role("status")
        .label(label.clone())
        .help(label)
        .child(dot)
        .child(text(count.to_string()).font(SMALL_STRONG).color(p.muted))
}

fn counts(counts: MemberCounts, p: &Palette) -> El {
    row()
        .key("member-counts")
        .w_full()
        .pt(16.0)
        .gap(16.0)
        .center()
        .child(count(
            "online",
            counts.online,
            el().size(10.0, 10.0).radius(5.0).fill(p.online),
            p,
        ))
        .child(count(
            "members",
            counts.total,
            el().size(10.0, 10.0).radius(5.0).border(2.5, p.muted),
            p,
        ))
}

fn row_key(s: &State, index: usize) -> Cow<'_, str> {
    s.client()
        .and_then(|client| client.snapshot.members.get(index))
        .map_or_else(|| format!("member-row-{index}"), MemberRow::key)
        .into()
}

fn row_at(s: &State, index: usize) -> El {
    s.client()
        .and_then(|client| client.snapshot.members.get(index))
        .map_or_else(
            || loading(index, palette()),
            |item| {
                col()
                    .w_full()
                    .pb(1.0)
                    .child(member(item, &s.settings, &s.images, palette()))
            },
        )
}

pub fn view(s: &State, client: &ClientScreen, channel: ChannelId, p: &Palette) -> El {
    let snapshot = &client.snapshot;
    col()
        .key(PANEL)
        .w(248.0)
        .h_full()
        .min_h(0.0)
        .border_sides([0.0, 0.0, 0.0, 1.0], p.separator)
        .child(controls::with_scroll_bar(
            col()
                .key(format!("members-{channel}"))
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .px(8.0)
                .pb(16.0)
                .gap(1.0)
                .scroll(ScrollSpec::default())
                .children(
                    snapshot
                        .member_counts
                        .filter(|_| s.settings.member_counts)
                        .map(|found| counts(found, p)),
                )
                .child(
                    col()
                        .key(LIST)
                        .w_full()
                        .growth(GrowthSpec::default())
                        .virtual_rows(snapshot.members.count(), ROW, row_key, row_at)
                        .virtual_rows_version(snapshot.members.version())
                        .on_visible_rows(|s: &mut State, rows| {
                            s.show_members(&rows);
                            false
                        }),
                ),
            p,
        ))
}
