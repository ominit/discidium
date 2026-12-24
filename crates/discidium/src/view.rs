mod call;
mod channel_header;
mod chat;
mod components;
mod composer;
mod confirm;
mod context;
mod controls;
mod emoji;
mod form;
mod forum;
mod friends;
mod group;
mod join;
mod lightbox;
mod locked;
mod login;
mod members;
mod message;
mod message_menu;
mod pins;
mod profile;
pub mod rail;
mod search;
mod settings;
#[cfg(all(windows, feature = "self-update"))]
pub mod setup;
mod sidebar;
mod status_menu;
mod switcher;
pub mod title_bar;
mod updating;

use std::sync::OnceLock;

use rune::{Color, Cx, El, HelpLook, col, el, oklch, row, text};

use crate::palette::{BODY, LABEL, Palette, SMALL_STRONG, TITLE};
use crate::snapshot::Place;
use crate::state::{ClientScreen, Screen, State};

const ROOT: &str = "client";
const ROOM_FOR_MEMBERS: f32 = 960.0;
const ROOM_FOR_ACTIVITY: f32 = 1080.0;

pub fn palette() -> &'static Palette {
    static PALETTE: OnceLock<Palette> = OnceLock::new();
    PALETTE.get_or_init(Palette::dark)
}

fn look<S>(cx: &mut Cx<S>, p: &Palette) {
    cx.help_look(
        HelpLook::system(true)
            .fill(p.popover)
            .ink(p.heading)
            .ring(1.0, p.outline)
            .radius(8.0)
            .padding(10.0, 7.0)
            .font(SMALL_STRONG)
            .delay(0.35),
    );
    cx.focus_ring(2.0, 1.0, p.link);
    cx.caption_color(p.text);
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let p = palette();
    look(cx, p);
    let body = match &s.screen {
        Screen::Starting => col()
            .w_full()
            .h_full()
            .center()
            .gap(16.0)
            .fill(p.rail)
            .child(controls::spinner(28.0, p))
            .child(text("Starting").font(BODY).color(p.muted)),
        Screen::Login(form) => login::view(form, s.can_use_password(), updating::card(s, p), p),
        Screen::Client(client) => screen(s, client, window_width(cx), p),
    };
    col()
        .w_full()
        .h_full()
        .fill(p.rail)
        .children(s.client().map(|client| controls::spot(client.spot)))
        .child(title_bar::view(s, cx.chrome_insets(), p))
        .child(col().w_full().grow(1.0).shrink().min_h(0.0).child(body))
}

fn window_width(cx: &Cx<State>) -> f32 {
    cx.layout(ROOT)
        .map_or(f32::INFINITY, |[left, _, right, _]| right - left)
}

fn screen(s: &State, client: &ClientScreen, width: f32, p: &Palette) -> El {
    if let Some(action) = &client.snapshot.required_action {
        return locked::view(action, updating::card(s, p), p);
    }
    let mut root = row()
        .key(ROOT)
        .w_full()
        .h_full()
        .fill(p.rail)
        .child(sidebar::view(s, client, p))
        .child(main_pane(s, client, width, p));
    root = root
        .children(context::view(client, p))
        .children(message_menu::view(client, &s.images, p))
        .children(client.status_menu.then(|| status_menu::view(s, client, p)))
        .children(updating::view(s, p))
        .children(client.emoji.as_ref().map(|panel| {
            let user = client.session.kind() == discidium_core::AccountKind::User;
            emoji::view(panel, user, &s.images, p)
        }))
        .children(client.snapshot.profile.clone().map(|mut profile| {
            if profile.own {
                profile.activity = sidebar::own_activity(s, client);
                profile.status = client.session.presence().status;
            }
            let heard = !profile.own
                && s.call().is_some_and(|(_, call)| {
                    let cache = client.session.cache();
                    cache.channel(call.channel).is_some_and(|channel| {
                        let mut people = cache.voice_members(channel).into_iter();
                        people.any(|state| state.user_id == profile.id)
                    })
                });
            let volume = heard.then(|| s.volume_of(profile.id));
            profile::view(
                &profile,
                s.settings.platform_indicators,
                volume,
                &s.images,
                p,
            )
        }));
    if let Some(page) = client.settings {
        root = root.child(settings::view(s, client, page, p));
    }
    root.children(client.switcher.as_ref().map(|switcher| {
        switcher::switcher_panel(switcher, client.forwarding.is_some(), &s.images, p)
    }))
    .children(
        client
            .group
            .as_ref()
            .map(|open| group::view(open, client, &s.images, p)),
    )
    .children(client.join.as_ref().map(|dialog| join::view(dialog, p)))
    .children(client.form.as_ref().map(|open| form::view(open, p)))
    .children(confirm::view(client, &s.images, p))
    .children(
        client
            .lightbox
            .as_ref()
            .map(|open| lightbox::view(open, &s.images, p)),
    )
}

fn main_pane(s: &State, client: &ClientScreen, width: f32, p: &Palette) -> El {
    let pane = col()
        .key("main")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .fill(p.chat)
        .children(chat::notices(client, p));
    let mut body = row()
        .key("main-body")
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0);
    let Some(channel) = &client.snapshot.channel else {
        let has_friends = client.session.capabilities().relationships;
        body = body.child(if client.place == Place::Home && has_friends {
            friends::view(s, client, width >= ROOM_FOR_ACTIVITY, p)
        } else if client.place == Place::Home {
            friends::bot_home(p)
        } else {
            chat::no_channel(p)
        });
        return pane.child(
            body.children(
                client
                    .search
                    .as_ref()
                    .map(|found| search::view(found, &s.images, p)),
            ),
        );
    };
    body = body.child(chat::view(s, client, channel, p));
    body = if let Some(found) = &client.search {
        body.child(search::view(found, &s.images, p))
    } else if let Some(pinned) = &client.snapshot.pins {
        body.child(pins::view(pinned.as_deref(), &s.images, p))
    } else if width >= ROOM_FOR_MEMBERS
        && s.settings.show_members
        && client.snapshot.members.count() > 0
    {
        body.child(members::view(s, client, channel.id, p))
    } else {
        body
    };
    pane.child(channel_header::view(s, client, channel, p))
        .child(body)
}

fn discord_color(color: u32) -> Option<Color> {
    rune::color::hex(&format!("#{color:06x}"))
}

fn avatar_color(seed: u64) -> Color {
    let hues = [25.0, 70.0, 145.0, 200.0, 260.0, 310.0];
    let index = usize::try_from(seed % 6).unwrap_or_default();
    oklch(0.58, 0.12, hues.get(index).copied().unwrap_or(260.0))
}

fn badge(count: u32, p: &Palette) -> El {
    let label = if count > 99 {
        "99+".to_owned()
    } else {
        count.to_string()
    };
    row()
        .h(16.0)
        .min_w(16.0)
        .px(4.0)
        .radius(8.0)
        .center()
        .fill(p.danger)
        .role("status")
        .label(format!("{count} mentions"))
        .child(text(label).font(crate::palette::BADGE).color(Color::WHITE))
}

fn avatar(initials: &str, seed: u64, size: f32, image: Option<&rune::image::Image>) -> El {
    if let Some(image) = image {
        return el()
            .size(size, size)
            .radius(size / 2.0)
            .pixels(image.pixels());
    }
    let shown: String = initials
        .chars()
        .take(if size < 28.0 { 1 } else { 2 })
        .collect();
    el().size(size, size)
        .radius(size / 2.0)
        .fill(avatar_color(seed))
        .center()
        .child(
            text(shown)
                .font(if size >= 64.0 {
                    TITLE
                } else if size < 28.0 {
                    crate::palette::BADGE
                } else {
                    LABEL
                })
                .color(Color::WHITE),
        )
}
