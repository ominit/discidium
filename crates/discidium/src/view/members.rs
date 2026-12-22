use rune::{Cursor, El, ScrollSpec, col, el, row, text};

use super::avatar;
use crate::images::Images;
use crate::palette::{CHANNEL, LABEL, Palette};
use crate::snapshot::MemberRow;
use crate::state::State;

pub fn view(rows: &[MemberRow], images: &Images, p: &Palette) -> El {
    col()
        .key("members")
        .w(240.0)
        .h_full()
        .min_h(0.0)
        .shrink()
        .fill(p.sidebar)
        .padding(8.0)
        .gap(2.0)
        .scroll(ScrollSpec::default())
        .children(rows.iter().map(|member| {
            match member {
                MemberRow::Group { key, label } => row()
                    .key(key.as_str())
                    .w_full()
                    .pt(16.0)
                    .pb(4.0)
                    .px(8.0)
                    .child(text(label.as_str()).font(LABEL).color(p.faint).truncate()),
                MemberRow::Member {
                    id,
                    name,
                    initials,
                    status,
                    avatar: url,
                    color,
                } => {
                    let image = url.as_deref().and_then(|url| images.get(url));
                    let user = *id;
                    let offline = matches!(
                        status,
                        discidium_core::model::Status::Offline
                            | discidium_core::model::Status::Invisible
                    );
                    row()
                        .key(format!("member-{id}"))
                        .w_full()
                        .h(42.0)
                        .px(8.0)
                        .gap(10.0)
                        .center_y()
                        .radius(4.0)
                        .hover(p.hover)
                        .cursor(Cursor::Pointer)
                        .role("button")
                        .label(name.clone())
                        .on_press(move |s: &mut State| s.open_profile(user))
                        .opacity(if offline { 0.45 } else { 1.0 })
                        .child(
                            el().size(32.0, 32.0)
                                .child(avatar(initials, id.get(), 32.0, image))
                                .child(
                                    el().size(12.0, 12.0)
                                        .radius(6.0)
                                        .border(2.0, p.sidebar)
                                        .fill(p.status(*status))
                                        .absolute(22.0, 22.0),
                                ),
                        )
                        .child(
                            text(name.as_str())
                                .font(CHANNEL)
                                .color(color.and_then(super::discord_color).unwrap_or(p.muted))
                                .truncate(),
                        )
                }
            }
        }))
}
