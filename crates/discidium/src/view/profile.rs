use discidium_core::model::RelationshipKind;
use rune::{Color, Cursor, El, ScrollSpec, col, el, row, text};

use super::{avatar, discord_color};
use crate::images::Images;
use crate::palette::{BADGE, LABEL, NAME, Palette, SMALL};
use crate::snapshot::ProfileView;
use crate::state::State;

fn button(key: String, label: &str, p: &Palette) -> El {
    row()
        .key(key)
        .h(32.0)
        .px(12.0)
        .center()
        .radius(4.0)
        .fill(p.accent)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .child(text(label.to_owned()).font(SMALL).color(Color::WHITE))
}

fn section(title: &str, p: &Palette) -> El {
    text(title.to_uppercase())
        .font(LABEL)
        .color(p.faint)
        .mt(12.0)
}

const LISTED: usize = 6;

fn shortened(names: &[String]) -> String {
    let shown = names
        .iter()
        .take(LISTED)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    match names.len().saturating_sub(LISTED) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

pub fn view(
    profile: &ProfileView,
    confirming: bool,
    platforms: bool,
    images: &Images,
    p: &Palette,
) -> El {
    let id = profile.id;
    let image = profile.avatar.as_deref().and_then(|url| images.get(url));
    let mut name = row()
        .gap(6.0)
        .center_y()
        .child(text(profile.name.as_str()).font(NAME).color(p.text));
    if profile.bot {
        name = name.child(
            row()
                .h(16.0)
                .px(4.0)
                .radius(4.0)
                .center()
                .fill(p.accent)
                .child(text("BOT").font(BADGE).color(Color::WHITE)),
        );
    }
    let mut card = col()
        .key("profile")
        .w(240.0)
        .h_full()
        .min_h(0.0)
        .padding(16.0)
        .gap(4.0)
        .fill(p.sidebar)
        .scroll(ScrollSpec::default())
        .child(
            row()
                .w_full()
                .justify_between()
                .child(
                    el().size(80.0, 80.0)
                        .child(avatar(&profile.initials, id.get(), 80.0, image))
                        .child(
                            el().size(22.0, 22.0)
                                .radius(11.0)
                                .border(4.0, p.sidebar)
                                .fill(p.status(profile.status))
                                .absolute(58.0, 58.0),
                        ),
                )
                .child(
                    el().key("profile-close")
                        .size(24.0, 24.0)
                        .radius(12.0)
                        .center()
                        .hover(p.hover)
                        .cursor(Cursor::Pointer)
                        .role("button")
                        .label("Close profile")
                        .on_press(move |s: &mut State| s.open_profile(id))
                        .child(text("✕").font(SMALL).color(p.muted)),
                ),
        )
        .child(name.mt(8.0))
        .child(
            text(match &profile.pronouns {
                Some(pronouns) => format!("{}, {pronouns}", profile.username),
                None => profile.username.clone(),
            })
            .font(SMALL)
            .color(p.muted)
            .wrap(),
        );
    if platforms && !profile.platforms.is_empty() {
        card = card.child(super::sidebar::platform_badges(&profile.platforms, p));
    }
    if !profile.badges.is_empty() {
        card = card.child(
            text(profile.badges.join(", "))
                .font(SMALL)
                .color(p.faint)
                .wrap(),
        );
    }
    if let Some(bio) = &profile.bio {
        card = card
            .child(section("About me", p))
            .child(super::message::small_rendered(bio, p));
    }
    card = card
        .child(section("Status", p))
        .child(
            text(crate::format::status_label(profile.status))
                .font(SMALL)
                .color(p.text),
        )
        .child(section("Discord member since", p))
        .child(text(profile.created.as_str()).font(SMALL).color(p.text));
    if !profile.roles.is_empty() {
        card = card
            .child(section("Roles", p))
            .child(
                row()
                    .w_full()
                    .gap(4.0)
                    .flex_wrap()
                    .children(profile.roles.iter().map(|(name, color)| {
                        let dot = color.and_then(discord_color).unwrap_or(p.muted);
                        row()
                            .h(22.0)
                            .px(6.0)
                            .gap(4.0)
                            .center_y()
                            .radius(4.0)
                            .fill(p.input)
                            .child(el().size(10.0, 10.0).radius(5.0).fill(dot))
                            .child(text(name.as_str()).font(SMALL).color(p.text))
                    })),
            );
    }
    for (title, names) in [
        ("Mutual servers", &profile.mutual_guilds),
        ("Mutual friends", &profile.mutual_friends),
    ] {
        if !names.is_empty() {
            card = card
                .child(section(title, p))
                .child(text(shortened(names)).font(SMALL).color(p.text).wrap());
        }
    }
    if !profile.connections.is_empty() {
        card = card
            .child(section("Connections", p))
            .children(profile.connections.iter().map(|(service, name)| {
                text(format!("{name} ({service})"))
                    .font(SMALL)
                    .color(p.text)
                    .wrap()
            }));
    }
    if !profile.own {
        let mut actions = row().w_full().gap(8.0).mt(16.0).child(
            button("profile-message".to_owned(), "Message", p)
                .on_press(move |s: &mut State| s.open_dm(id)),
        );
        if profile.relationship == Some(RelationshipKind::Incoming) {
            actions = actions.child(
                button("profile-accept".to_owned(), "Accept request", p)
                    .on_press(move |s: &mut State| s.accept_friend(id)),
            );
        }
        actions = if !profile.can_block {
            actions
        } else if profile.relationship == Some(RelationshipKind::Blocked) {
            actions.child(
                button("profile-unblock".to_owned(), "Unblock", p)
                    .fill(p.input)
                    .on_press(move |s: &mut State| s.remove_friend(id)),
            )
        } else {
            actions.child(
                button(
                    "profile-block".to_owned(),
                    if confirming {
                        "Click again to block"
                    } else {
                        "Block"
                    },
                    p,
                )
                .fill(p.danger)
                .on_press(move |s: &mut State| s.block(id)),
            )
        };
        card = card.child(actions.flex_wrap());
    }
    card
}
