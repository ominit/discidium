use discidium_core::model::Status;
use rune::{Cursor, El, ScrollSpec, Tx, col, icon, row, text};

use super::controls::{self, Face, face, server_tag};
use crate::icons;
use crate::images::Images;
use crate::palette::{CHANNEL, LABEL, Palette, TIME};
use crate::snapshot::MemberRow;
use crate::state::{Spot, State};

fn member(member: &MemberRow, images: &Images, p: &Palette) -> El {
    let (id, name, initials, status, avatar, color, tag, activity, owner, bot) = match member {
        MemberRow::Group { key, label } => {
            return row()
                .key(key.as_str())
                .w_full()
                .pt(16.0)
                .pb(4.0)
                .px(8.0)
                .child(text(label.as_str()).font(LABEL).color(p.muted).truncate());
        }
        MemberRow::Member {
            id,
            name,
            initials,
            status,
            avatar,
            color,
            tag,
            activity,
            owner,
            bot,
        } => (
            *id, name, initials, *status, avatar, *color, tag, activity, *owner, *bot,
        ),
    };
    let offline = matches!(status, Status::Offline | Status::Invisible);
    let mut heading = row().gap(6.0).center_y().child(
        text(name.as_str())
            .font(CHANNEL)
            .color(color.and_then(super::discord_color).unwrap_or(p.text))
            .truncate()
            .shrink()
            .min_w(0.0),
    );
    if bot {
        heading = heading.child(controls::tag("APP", p.accent));
    }
    if let Some(tag) = tag {
        heading = heading.child(server_tag(tag, images, p));
    }
    if owner {
        heading = heading.child(icon(&icons::CROWN, 13.0).color(p.idle).help("Server owner"));
    }
    row()
        .key(format!("member-{id}"))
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
        .on_press_tx(move |s: &mut State, tx: &mut Tx| s.open_profile(id, Spot::of(tx)))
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
                    .map(|activity| text(activity.as_str()).font(TIME).color(p.muted).truncate()),
            ),
        )
}

pub fn view(rows: &[MemberRow], images: &Images, p: &Palette) -> El {
    col()
        .key("members")
        .w(248.0)
        .h_full()
        .min_h(0.0)
        .px(8.0)
        .pb(16.0)
        .gap(1.0)
        .border_sides([0.0, 0.0, 0.0, 1.0], p.separator)
        .scroll(ScrollSpec::default())
        .children(rows.iter().map(|item| member(item, images, p)))
}
