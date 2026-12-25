use std::f32::consts::PI;

use rune::{Color, Cursor, El, SurfaceFit, col, el, icon, row, text};

use super::super::controls::{server_tag, status_dot, tag};
use super::super::{avatar, avatar_color, discord_color};
use crate::format::{status_label, stopwatch};
use crate::icons;
use crate::images::Images;
use crate::palette::{
    BADGE, DETAIL, DETAIL_STRONG, HEADLINE, LABEL, PERSON, Palette, SMALL, SMALL_STRONG, TIME,
};
use crate::snapshot::{Doing, Playing, ProfileView};
use crate::state::profile::ProfileTab;
use crate::state::{State, unix_ms};

const PICTURES: usize = 3;
const CHIP: f32 = 268.0;
const DARK_ENOUGH: f32 = 0.035;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage {
    Card,
    Full,
}

impl Stage {
    const fn banner(self) -> f32 {
        match self {
            Self::Card => 105.0,
            Self::Full => 180.0,
        }
    }

    const fn picture(self) -> f32 {
        match self {
            Self::Card => 80.0,
            Self::Full => 120.0,
        }
    }

    const fn ring(self) -> f32 {
        match self {
            Self::Card => 6.0,
            Self::Full => 8.0,
        }
    }

    pub(super) const fn margin(self) -> f32 {
        match self {
            Self::Card => 16.0,
            Self::Full => 24.0,
        }
    }

    pub(super) const fn corners(self) -> [f32; 4] {
        match self {
            Self::Card => [9.0, 9.0, 0.0, 0.0],
            Self::Full => [11.0, 11.0, 0.0, 0.0],
        }
    }

    fn picture_top(self) -> f32 {
        self.banner() - self.picture() * 0.55
    }
}

#[derive(Clone, Copy)]
pub(super) struct Skin {
    pub top: Color,
    bottom: Color,
}

impl Skin {
    pub(super) fn of(profile: &ProfileView, base: Color) -> Self {
        let themed = profile
            .theme
            .and_then(|[top, bottom]| Some((discord_color(top)?, discord_color(bottom)?)));
        match themed {
            Some((top, bottom)) => Self {
                top: darkened(top),
                bottom: darkened(bottom),
            },
            None => Self {
                top: base,
                bottom: base,
            },
        }
    }

    pub(super) fn middle(self) -> Color {
        self.top.mix(self.bottom, 0.5)
    }

    pub(super) fn paint(self, card: El) -> El {
        if self.top == self.bottom {
            card.fill(self.top)
        } else {
            card.fill(self.top)
                .linear_gradient(PI, [(0.0, self.top), (0.3, self.top), (1.0, self.bottom)])
        }
    }
}

pub(super) fn darkened(color: Color) -> Color {
    let dimmed = color.mix(Color::BLACK, 0.6);
    let light = dimmed.luminance();
    if light <= DARK_ENOUGH {
        dimmed
    } else {
        dimmed.mix(Color::BLACK, 1.0 - DARK_ENOUGH / light)
    }
}

fn banner_color(profile: &ProfileView, base: Color) -> Color {
    profile
        .accent
        .or_else(|| profile.theme.map(|[top, _]| top))
        .and_then(discord_color)
        .unwrap_or_else(|| avatar_color(profile.id.get()).mix(base, 0.45))
}

pub(super) fn header(
    profile: &ProfileView,
    stage: Stage,
    skin: Skin,
    images: &Images,
    p: &Palette,
) -> El {
    let banner = profile.banner.as_deref().and_then(|url| images.get(url));
    let across = stage.margin() + stage.picture() + 12.0;
    el().w_full()
        .h(stage.picture_top() + stage.picture())
        .child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h(stage.banner())
                .corners(stage.corners())
                .fill(banner_color(profile, p.popover))
                .children(banner.map(|image| {
                    el().w_full()
                        .h_full()
                        .corners(stage.corners())
                        .pixels_fit(image.pixels(), SurfaceFit::Fill)
                })),
        )
        .child(picture(profile, stage, skin.top, images, p).absolute(
            stage.margin() - stage.ring(),
            stage.picture_top() - stage.ring(),
        ))
        .children(profile.custom_status.as_ref().map(|status| {
            row()
                .pin(Some(across), Some(stage.banner() + 7.0), Some(12.0), None)
                .child(
                    row()
                        .key("profile-status")
                        .shrink()
                        .min_w(0.0)
                        .h(28.0)
                        .px(10.0)
                        .center_y()
                        .radius(14.0)
                        .fill(p.card)
                        .border(1.0, p.outline)
                        .help(status.clone())
                        .child(
                            text(status.as_str())
                                .font(SMALL)
                                .color(p.text)
                                .truncate()
                                .shrink()
                                .min_w(0.0),
                        ),
                )
        }))
}

fn picture(profile: &ProfileView, stage: Stage, ring: Color, images: &Images, p: &Palette) -> El {
    let id = profile.id;
    let size = stage.picture();
    let edge = stage.ring();
    let outer = size + 2.0 * edge;
    let image = profile.picture.as_deref().and_then(|url| images.get(url));
    let face = avatar(&profile.initials, id.get(), size, image);
    let mut framed = el().size(outer, outer).radius(outer / 2.0).fill(ring);
    framed = match stage {
        Stage::Full => framed.child(face.absolute(edge, edge)),
        Stage::Card => framed.hover_group().child(face.absolute(edge, edge)).child(
            el().key("profile-picture")
                .absolute(edge, edge)
                .size(size, size)
                .radius(size / 2.0)
                .center()
                .fill(p.scrim)
                .group_opacity(0.0, 1.0)
                .cursor(Cursor::Pointer)
                .role("button")
                .label("View full profile")
                .focusable(true)
                .on_press(move |s: &mut State| s.show_full_profile(id, ProfileTab::About))
                .child(text("View").font(LABEL).color(Color::WHITE)),
        ),
    };
    framed.children(profile.status.map(|status| {
        let dot = size / 5.0;
        let around = dot + 2.0 * edge;
        let at = edge + size * 0.856 - around / 2.0;
        el().size(around, around)
            .radius(around / 2.0)
            .center()
            .fill(ring)
            .absolute(at, at)
            .help(status_label(status))
            .child(status_dot(status, dot, ring, p))
    }))
}

pub(super) fn more_button(p: &Palette) -> El {
    el().key("profile-more")
        .size(30.0, 30.0)
        .radius(15.0)
        .center()
        .fill(Color::BLACK.alpha(0.5))
        .hover(Color::WHITE.alpha(0.15))
        .press(Color::WHITE.alpha(0.25))
        .cursor(Cursor::Pointer)
        .role("button")
        .label("More")
        .help("More")
        .focusable(true)
        .on_press(|s: &mut State| s.toggle_profile_menu())
        .child(icon(&icons::MORE, 18.0).color(p.heading))
}

pub(super) fn name(
    profile: &ProfileView,
    stage: Stage,
    platforms: bool,
    images: &Images,
    p: &Palette,
) -> El {
    let mut name = row().w_full().gap(6.0).center_y().child(
        text(profile.name.as_str())
            .font(if stage == Stage::Card {
                PERSON
            } else {
                HEADLINE
            })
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
        name = name.child(super::super::sidebar::platform_badges(
            &profile.platforms,
            p,
        ));
    }
    name
}

fn dot(p: &Palette) -> El {
    el().size(4.0, 4.0).radius(2.0).fill(p.muted)
}

pub(super) fn handle(profile: &ProfileView, images: &Images, p: &Palette) -> El {
    let mut line = row().w_full().gap(6.0).flex_wrap().center_y().child(
        text(profile.username.as_str())
            .font(DETAIL)
            .color(p.text)
            .wrap_anywhere(),
    );
    if let Some(pronouns) = &profile.pronouns {
        line = line.child(dot(p)).child(
            text(pronouns.as_str())
                .font(DETAIL)
                .color(p.text)
                .wrap_anywhere(),
        );
    }
    if profile.badges.is_empty() {
        return line;
    }
    line.child(
        row()
            .gap(2.0)
            .flex_wrap()
            .children(profile.badges.iter().map(|badge| {
                let image = badge.icon.as_deref().and_then(|url| images.get(url));
                el().size(20.0, 20.0)
                    .center()
                    .role("img")
                    .label(badge.label.clone())
                    .help(badge.label.clone())
                    .child(image.map_or_else(
                        || icon(&icons::STAR, 16.0).color(p.muted),
                        |image| {
                            el().size(20.0, 20.0)
                                .pixels_fit(image.pixels(), SurfaceFit::Fit)
                        },
                    ))
            })),
    )
}

pub(super) fn server_picture(
    initials: &str,
    icon: Option<&str>,
    size: f32,
    images: &Images,
    p: &Palette,
) -> El {
    let shape = el().size(size, size).radius((size * 0.3).round());
    if let Some(image) = icon.and_then(|url| images.get(url)) {
        return shape.pixels(image.pixels());
    }
    let shown: String = initials
        .chars()
        .take(if size < 28.0 { 1 } else { 2 })
        .collect();
    shape.center().fill(p.selected).child(
        text(shown)
            .font(if size < 28.0 { BADGE } else { LABEL })
            .color(p.text),
    )
}

fn pile(pictures: Vec<El>, round: bool, ring: Color) -> El {
    row()
        .center_y()
        .children(pictures.into_iter().enumerate().map(|(index, picture)| {
            if index == 0 {
                return picture;
            }
            el().size(20.0, 20.0)
                .ml(-6.0)
                .radius(if round { 10.0 } else { 7.0 })
                .center()
                .fill(ring)
                .child(picture)
        }))
}

fn mutual_button(
    key: &str,
    label: String,
    tab: ProfileTab,
    pictures: Option<El>,
    profile: &ProfileView,
    p: &Palette,
) -> El {
    let id = profile.id;
    let alone = profile.mutual_friends.is_empty() || profile.mutual_servers.is_empty();
    row()
        .key(key.to_owned())
        .shrink()
        .min_w(0.0)
        .h(20.0)
        .gap(5.0)
        .center_y()
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .hover_group()
        .on_press(move |s: &mut State| s.show_full_profile(id, tab))
        .children(pictures)
        .child(
            text(label)
                .font(if alone { DETAIL } else { TIME })
                .color(p.muted)
                .truncate()
                .shrink()
                .min_w(0.0)
                .group_color(p.heading),
        )
}

pub(super) fn servers_label(profile: &ProfileView) -> String {
    match (profile.mutual_servers.len(), profile.every_server_known) {
        (1, true) => "1 mutual server".to_owned(),
        (count, true) => format!("{count} mutual servers"),
        (1, false) => "Seen in 1 server".to_owned(),
        (count, false) => format!("Seen in {count} servers"),
    }
}

pub(super) fn friends_label(profile: &ProfileView) -> String {
    match profile.mutual_friends.len() {
        1 => "1 mutual friend".to_owned(),
        count => format!("{count} mutual friends"),
    }
}

pub(super) fn mutual_line(
    profile: &ProfileView,
    skin: Skin,
    images: &Images,
    p: &Palette,
) -> Option<El> {
    let friends = !profile.mutual_friends.is_empty();
    let servers = !profile.mutual_servers.is_empty();
    if !friends && !servers {
        return None;
    }
    let mut line = row().key("profile-mutual").w_full().gap(6.0).center_y();
    if friends {
        let faces = profile.mutual_friends.iter().take(PICTURES).map(|friend| {
            let image = friend.avatar.as_deref().and_then(|url| images.get(url));
            avatar(&friend.initials, friend.id.get(), 16.0, image)
        });
        line = line.child(mutual_button(
            "profile-friends",
            friends_label(profile),
            ProfileTab::Friends,
            Some(pile(faces.collect(), true, skin.top)),
            profile,
            p,
        ));
    }
    if servers {
        let icons = profile.mutual_servers.iter().take(PICTURES).map(|server| {
            server_picture(&server.initials, server.icon.as_deref(), 16.0, images, p)
        });
        line = line.children(friends.then(|| dot(p))).child(mutual_button(
            "profile-servers",
            servers_label(profile),
            ProfileTab::Servers,
            (!friends).then(|| pile(icons.collect(), false, skin.top)),
            profile,
            p,
        ));
    }
    Some(line)
}

pub(super) fn block(title: &str, body: El, p: &Palette) -> El {
    col()
        .key(format!("profile-{title}"))
        .w_full()
        .gap(6.0)
        .child(text(title.to_owned()).font(LABEL).color(p.heading))
        .child(body)
}

pub(super) fn roles(profile: &ProfileView, most: Option<usize>, p: &Palette) -> El {
    let shown = most.unwrap_or(profile.roles.len());
    let hidden = profile.roles.len().saturating_sub(shown);
    let id = profile.id;
    let chip = || {
        row()
            .h(24.0)
            .max_w(CHIP)
            .px(8.0)
            .gap(6.0)
            .center_y()
            .radius(6.0)
            .fill(p.hover)
            .border(1.0, p.separator)
    };
    row()
        .w_full()
        .gap(4.0)
        .flex_wrap()
        .children(profile.roles.iter().take(shown).map(|(name, color)| {
            chip()
                .child(
                    el().size(10.0, 10.0)
                        .radius(5.0)
                        .fill(color.and_then(discord_color).unwrap_or(p.muted)),
                )
                .child(
                    text(name.as_str())
                        .font(SMALL)
                        .color(p.text)
                        .truncate()
                        .shrink()
                        .min_w(0.0),
                )
        }))
        .children((hidden > 0).then(|| {
            chip()
                .key("profile-more-roles")
                .hover(p.selected)
                .cursor(Cursor::Pointer)
                .role("button")
                .label(format!("Show {hidden} more roles"))
                .focusable(true)
                .on_press(move |s: &mut State| s.show_full_profile(id, ProfileTab::About))
                .child(text(format!("+{hidden}")).font(SMALL_STRONG).color(p.muted))
        }))
}

fn heading(playing: &Playing) -> String {
    match playing.doing {
        Doing::Playing => "Playing".to_owned(),
        Doing::Streaming => format!("Streaming on {}", playing.name),
        Doing::Listening => format!("Listening to {}", playing.name),
        Doing::Watching => format!("Watching {}", playing.name),
        Doing::Competing => "Competing in".to_owned(),
    }
}

pub(super) fn activity(playing: &Playing, images: &Images, p: &Palette) -> El {
    let named_above = !matches!(playing.doing, Doing::Playing | Doing::Competing);
    let mut lines = [playing.detail.as_deref(), playing.state.as_deref()]
        .into_iter()
        .flatten();
    let title = if named_above {
        lines.next().unwrap_or(&playing.name)
    } else {
        &playing.name
    };
    let glyph = if playing.doing == Doing::Listening {
        &icons::MUSIC
    } else {
        &icons::CONSOLE
    };
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(
            text(title.to_owned())
                .font(DETAIL_STRONG)
                .color(p.heading)
                .truncate(),
        )
        .children(lines.map(|line| text(line.to_owned()).font(SMALL).color(p.text).truncate()))
        .children(playing.since_ms.map(|since| {
            row()
                .gap(4.0)
                .center_y()
                .child(icon(glyph, 14.0).color(p.online_text))
                .child(
                    text(format!("{} elapsed", stopwatch(since, unix_ms())))
                        .font(SMALL)
                        .color(p.online_text),
                )
        }));
    let art = playing
        .image
        .as_deref()
        .and_then(|url| images.get(url))
        .map(|image| {
            el().size(60.0, 60.0)
                .radius(8.0)
                .pixels_fit(image.pixels(), SurfaceFit::Fill)
        });
    col()
        .w_full()
        .padding(8.0)
        .gap(8.0)
        .radius(8.0)
        .fill(p.hover)
        .child(
            text(heading(playing))
                .font(LABEL)
                .color(p.heading)
                .truncate(),
        )
        .child(
            row()
                .w_full()
                .gap(10.0)
                .center_y()
                .children(art)
                .child(words),
        )
}
