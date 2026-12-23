use discidium_core::model::RelationshipKind;
use rune::{El, ScrollSpec, Side, col, el, row, text};

use super::controls::{
    Tone, at_spot, button, divider, icon_button, popover, section, server_tag, slider, status_dot,
    tag,
};
use super::{avatar, avatar_color, discord_color};
use crate::icons;
use crate::images::Images;
use crate::palette::{HEADLINE, Palette, SMALL, SMALL_STRONG};
use crate::snapshot::ProfileView;
use crate::state::State;

const LISTED: usize = 6;
const PICTURE: f32 = 80.0;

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

fn block(title: &str, body: El, p: &Palette) -> El {
    col().w_full().gap(4.0).child(section(title, p)).child(body)
}

fn words(value: String, p: &Palette) -> El {
    text(value).font(SMALL).color(p.text).wrap_anywhere()
}

fn actions(profile: &ProfileView, p: &Palette) -> El {
    let id = profile.id;
    let mut actions = row().w_full().gap(8.0).flex_wrap().child(
        button("profile-message", "Message", Tone::Primary, p)
            .on_press(move |s: &mut State| s.open_dm(id)),
    );
    if profile.relationship == Some(RelationshipKind::Incoming) {
        actions = actions.child(
            button("profile-accept", "Accept request", Tone::Secondary, p)
                .on_press(move |s: &mut State| s.accept_friend(id)),
        );
    }
    if profile.relationship == Some(RelationshipKind::Friend) {
        actions = actions.child(
            button("profile-unfriend", "Remove friend", Tone::Secondary, p)
                .on_press(move |s: &mut State| s.unfriend(id)),
        );
    }
    if !profile.can_block {
        return actions;
    }
    actions.child(if profile.relationship == Some(RelationshipKind::Blocked) {
        button("profile-unblock", "Unblock", Tone::Secondary, p)
            .on_press(move |s: &mut State| s.remove_friend(id))
    } else {
        button("profile-block", "Block", Tone::Secondary, p)
            .on_press(move |s: &mut State| s.block(id))
    })
}

fn picture(profile: &ProfileView, images: &Images, p: &Palette) -> El {
    let image = profile.avatar.as_deref().and_then(|url| images.get(url));
    el().size(PICTURE + 10.0, PICTURE + 10.0)
        .radius(PICTURE / 2.0 + 5.0)
        .fill(p.popover)
        .center()
        .child(avatar(&profile.initials, profile.id.get(), PICTURE, image))
        .child(
            status_dot(profile.status, 16.0, p.popover, p).absolute(PICTURE - 16.0, PICTURE - 16.0),
        )
}

fn details(profile: &ProfileView, images: &Images, p: &Palette) -> El {
    let mut list = col().w_full().gap(14.0);
    if let Some(bio) = &profile.bio {
        list = list.child(block(
            "About me",
            super::message::small_rendered(bio, images, p),
            p,
        ));
    }
    list = list.child(block(
        "On Discord since",
        words(profile.created.clone(), p),
        p,
    ));
    if !profile.roles.is_empty() {
        list = list.child(block(
            "Roles",
            row()
                .w_full()
                .gap(4.0)
                .flex_wrap()
                .children(profile.roles.iter().map(|(name, color)| {
                    row()
                        .h(24.0)
                        .px(8.0)
                        .gap(6.0)
                        .center_y()
                        .radius(6.0)
                        .fill(p.selected)
                        .child(
                            el().size(10.0, 10.0)
                                .radius(5.0)
                                .fill(color.and_then(discord_color).unwrap_or(p.muted)),
                        )
                        .child(text(name.as_str()).font(SMALL).color(p.text))
                })),
            p,
        ));
    }
    for (title, names) in [
        ("Mutual servers", &profile.mutual_guilds),
        ("Mutual friends", &profile.mutual_friends),
        ("Badges", &profile.badges),
    ] {
        if !names.is_empty() {
            list = list.child(block(title, words(shortened(names), p), p));
        }
    }
    if !profile.connections.is_empty() {
        let names: Vec<String> = profile
            .connections
            .iter()
            .map(|(service, name)| format!("{name} ({service})"))
            .collect();
        list = list.child(block("Connections", words(shortened(&names), p), p));
    }
    list
}

pub fn view(
    profile: &ProfileView,
    platforms: bool,
    volume: Option<u16>,
    images: &Images,
    p: &Palette,
) -> El {
    let mut name = row().w_full().gap(8.0).center_y().child(
        text(profile.name.as_str())
            .font(HEADLINE)
            .color(p.heading)
            .truncate()
            .shrink()
            .min_w(0.0),
    );
    if profile.bot {
        name = name.child(tag("APP", p.accent));
    }
    if let Some(tag) = &profile.tag {
        name = name.child(server_tag(tag, images, p));
    }
    if platforms && !profile.platforms.is_empty() {
        name = name.child(super::sidebar::platform_badges(&profile.platforms, p));
    }
    let subtitle = match &profile.pronouns {
        Some(pronouns) => format!("{} ({pronouns})", profile.username),
        None => profile.username.clone(),
    };
    let mut body = col().w_full().px(16.0).pb(16.0).gap(14.0).child(
        col()
            .w_full()
            .child(name)
            .child(
                text(subtitle)
                    .font(SMALL_STRONG)
                    .color(p.muted)
                    .wrap_anywhere(),
            )
            .children(
                profile
                    .activity
                    .clone()
                    .map(|activity| words(activity, p).pt(6.0)),
            ),
    );
    if !profile.own {
        body = body.child(actions(profile, p));
    }
    if let Some(volume) = volume {
        let id = profile.id;
        body = body.child(block(
            "Call volume",
            slider(
                "profile-volume".to_owned(),
                "Call volume",
                volume,
                200,
                p,
                move |s: &mut State, volume| s.set_volume(id, volume),
            ),
            p,
        ));
    }
    let card = popover("profile", p)
        .w(320.0)
        .clip_rounded(10.0)
        .role("dialog")
        .label(format!("{}'s profile", profile.name))
        .modal(true, |s: &mut State| s.close_profile())
        .modal_secondary_repost(true)
        .child(
            col()
                .key("profile-scroll")
                .w_full()
                .max_h(560.0)
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(
                    el().w_full()
                        .h(68.0)
                        .fill(avatar_color(profile.id.get()).mix(p.popover, 0.45)),
                )
                .child(el().px(11.0).mt(-45.0).child(picture(profile, images, p)))
                .child(body.child(divider(p)).child(details(profile, images, p))),
        )
        .child(
            icon_button("profile-close", "Close", &icons::CLOSE, 28.0, p)
                .fill(p.scrim.alpha(0.4))
                .pin(None, Some(8.0), Some(8.0), None)
                .on_press(|s: &mut State| s.close_profile()),
        );
    at_spot(card, Side::Right)
}
