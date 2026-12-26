use rune::{Color, Cursor, El, ScrollSpec, col, el, row, text};

use super::super::controls::{Face, Tone, button, dialog, face, icon_button, note};
use super::parts::{self, Skin, Stage};
use crate::icons;
use crate::images::Images;
use crate::palette::{BODY_STRONG, Palette, SMALL, SMALL_STRONG};
use crate::snapshot::ProfileView;
use crate::state::State;
use crate::state::notes::NoteEdit;
use crate::state::profile::ProfileTab;

const WIDTH: f32 = 600.0;
const HEIGHT: f32 = 680.0;

pub(super) fn view(
    profile: &ProfileView,
    tab: ProfileTab,
    note: Option<&NoteEdit>,
    platforms: bool,
    images: &Images,
    p: &Palette,
) -> El {
    let skin = Skin::of(profile, p.popover);
    let margin = Stage::Full.margin();
    let id = profile.id;
    let actions = row()
        .gap(8.0)
        .children(super::request(profile, p))
        .children(profile.can_message.then(|| {
            button("profile-full-chat", "Message", Tone::Primary, p)
                .on_press(move |s: &mut State| s.open_dm(id))
        }));
    let about = row()
        .w_full()
        .px(margin)
        .pt(12.0)
        .gap(16.0)
        .items_start()
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(6.0)
                .child(parts::name(profile, Stage::Full, platforms, images, p))
                .child(parts::handle(profile, images, p)),
        )
        .child(actions);
    let inside = match tab {
        ProfileTab::About => details(profile, note, images, p),
        ProfileTab::Activity => activity(profile, images, p),
        ProfileTab::Friends => friends(profile, skin, images, p),
        ProfileTab::Servers => servers(profile, images, p),
    };
    let card = col()
        .w(WIDTH)
        .h(HEIGHT)
        .shrink()
        .min_h(0.0)
        .clip_rounded(12.0)
        .child(
            skin.paint(col().w_full().h_full().min_h(0.0))
                .child(parts::header(
                    profile,
                    Stage::Full,
                    skin,
                    parts::status_bubble(profile, p),
                    images,
                    p,
                ))
                .child(about)
                .child(tabs(profile, tab, p))
                .child(
                    col()
                        .key(format!("profile-pane-{tab:?}"))
                        .w_full()
                        .grow(1.0)
                        .shrink()
                        .min_h(0.0)
                        .px(margin)
                        .py(16.0)
                        .scroll(ScrollSpec::default())
                        .child(inside),
                ),
        )
        .child(
            row()
                .pin(None, Some(12.0), Some(12.0), None)
                .gap(8.0)
                .child(parts::more_button(p))
                .child(
                    icon_button("profile-close", "Close", &icons::CLOSE, 30.0, p)
                        .radius(15.0)
                        .fill(Color::BLACK.alpha(0.5))
                        .on_press(|s: &mut State| s.close_profile()),
                ),
        );
    dialog(
        "profile-full",
        &format!("{}'s full profile", profile.name),
        p,
        |s: &mut State| s.close_profile(),
        card,
    )
}

fn tabs(profile: &ProfileView, current: ProfileTab, p: &Palette) -> El {
    let id = profile.id;
    let friends = !profile.mutual_friends.is_empty() || current == ProfileTab::Friends;
    let servers = !profile.mutual_servers.is_empty() || current == ProfileTab::Servers;
    let shown = [
        Some(("profile-tab-about", "About".to_owned(), ProfileTab::About)),
        Some((
            "profile-tab-activity",
            "Activity".to_owned(),
            ProfileTab::Activity,
        )),
        friends.then(|| {
            (
                "profile-tab-friends",
                parts::friends_label(profile),
                ProfileTab::Friends,
            )
        }),
        servers.then(|| {
            (
                "profile-tab-servers",
                parts::servers_label(profile),
                ProfileTab::Servers,
            )
        }),
    ];
    row()
        .w_full()
        .mt(12.0)
        .px(Stage::Full.margin())
        .gap(24.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], p.separator)
        .children(shown.into_iter().flatten().map(|(key, label, tab)| {
            let chosen = tab == current;
            col()
                .key(key)
                .h(36.0)
                .cursor(Cursor::Pointer)
                .role("tab")
                .label(label.clone())
                .checked(chosen)
                .focusable(true)
                .hover_group()
                .on_press(move |s: &mut State| s.show_full_profile(id, tab))
                .child(
                    el().grow(1.0).center().child(
                        text(label)
                            .font(SMALL_STRONG)
                            .color(if chosen { p.heading } else { p.muted })
                            .group_color(p.heading),
                    ),
                )
                .child(el().w_full().h(2.0).fill(if chosen {
                    p.heading
                } else {
                    Color::TRANSPARENT
                }))
        }))
}

fn details(profile: &ProfileView, note: Option<&NoteEdit>, images: &Images, p: &Palette) -> El {
    let words = |value: String| text(value).font(SMALL).color(p.text).wrap_anywhere();
    let mut list = col().w_full().gap(16.0);
    if let Some(bio) = &profile.bio {
        list = list.child(parts::block(
            "About me",
            super::super::message::small_rendered(bio, images, p),
            p,
        ));
    }
    list = list.children(note.map(|note| super::super::note::block(note, p)));
    list = list.child(parts::block(
        "On Discord since",
        words(profile.created.clone()),
        p,
    ));
    if !profile.roles.is_empty() {
        list = list.child(parts::block("Roles", parts::roles(profile, None, p), p));
    }
    if !profile.connections.is_empty() {
        list = list.child(parts::block(
            "Connections",
            col().w_full().gap(4.0).children(
                profile
                    .connections
                    .iter()
                    .map(|(service, name)| words(format!("{name} on {service}"))),
            ),
            p,
        ));
    }
    list
}

fn activity(profile: &ProfileView, images: &Images, p: &Palette) -> El {
    if profile.playing.is_empty() {
        return note("Nothing right now.", p);
    }
    col().w_full().gap(12.0).children(
        profile
            .playing
            .iter()
            .enumerate()
            .map(|(index, playing)| super::activity::view(index, playing, images, p)),
    )
}

fn line(key: String, label: &str, picture: El, detail: Option<&str>, p: &Palette) -> El {
    row()
        .key(key)
        .w_full()
        .h(52.0)
        .px(8.0)
        .gap(12.0)
        .center_y()
        .radius(8.0)
        .hover(p.hover)
        .press(p.selected)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .child(picture)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text(label.to_owned())
                        .font(BODY_STRONG)
                        .color(p.heading)
                        .truncate(),
                )
                .children(detail.map(|detail| {
                    text(detail.to_owned())
                        .font(SMALL)
                        .color(p.muted)
                        .truncate()
                })),
        )
}

fn friends(profile: &ProfileView, skin: Skin, images: &Images, p: &Palette) -> El {
    col()
        .w_full()
        .gap(2.0)
        .children(profile.mutual_friends.iter().map(|friend| {
            let id = friend.id;
            let picture = face(
                &Face {
                    initials: &friend.initials,
                    seed: id.get(),
                    image: friend.avatar.as_deref().and_then(|url| images.get(url)),
                    status: Some(friend.status),
                },
                36.0,
                skin.middle(),
                p,
            );
            line(
                format!("profile-friend-{id}"),
                &friend.name,
                picture,
                Some(&friend.username),
                p,
            )
            .on_press(move |s: &mut State| s.show_full_profile(id, ProfileTab::About))
        }))
}

fn servers(profile: &ProfileView, images: &Images, p: &Palette) -> El {
    col()
        .w_full()
        .gap(2.0)
        .children(profile.mutual_servers.iter().map(|server| {
            let id = server.id;
            let picture =
                parts::server_picture(&server.initials, server.icon.as_deref(), 36.0, images, p);
            line(
                format!("profile-server-{id}"),
                &server.name,
                picture,
                server.nickname.as_deref(),
                p,
            )
            .on_press(move |s: &mut State| s.visit_server(id))
        }))
}
