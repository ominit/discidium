mod chat;
mod components;
mod context;
mod emoji;
mod form;
mod forum;
mod friends;
mod join;
mod lightbox;
mod login;
mod members;
mod message;
mod pins;
mod profile;
mod rail;
mod search;
mod settings;
mod sidebar;
mod switcher;

use std::sync::OnceLock;

use rune::{Color, Cx, El, col, el, oklch, text};

use crate::palette::{BODY, LABEL, Palette, TITLE};

use crate::state::{Screen, State};

pub fn palette() -> &'static Palette {
    static PALETTE: OnceLock<Palette> = OnceLock::new();
    PALETTE.get_or_init(Palette::dark)
}

pub fn view(s: &State, _cx: &mut Cx<State>) -> El {
    let p = palette();
    match &s.screen {
        Screen::Starting => col()
            .w_full()
            .h_full()
            .center()
            .fill(p.rail)
            .child(text("Starting...").font(BODY).color(p.muted)),
        Screen::Login(form) => login::view(form, s.can_use_password(), p),
        Screen::Client(client) => rune::row()
            .w_full()
            .h_full()
            .fill(p.chat)
            .child(rail::view(client, &s.images, p))
            .child(sidebar::view(s, client, p))
            .child(if client.settings_open {
                settings::view(s, p)
            } else {
                chat::view(client, s.platform_indicators, &s.images, p)
            })
            .children(if let Some(profile) = &client.snapshot.profile {
                Some(profile::view(
                    profile,
                    client.confirm_block,
                    s.platform_indicators,
                    &s.images,
                    p,
                ))
            } else if let Some(found) = &client.search {
                Some(search::view(found, p))
            } else if let Some(pinned) = &client.snapshot.pins {
                Some(pins::view(pinned.as_deref(), p))
            } else {
                (!client.settings_open
                    && client.channel.is_some()
                    && !client.snapshot.members.is_empty())
                .then(|| members::view(&client.snapshot.members, &s.images, p))
            })
            .children(context::view(client, p))
            .children(client.join.as_ref().map(|dialog| join::view(dialog, p)))
            .children(client.form.as_ref().map(|open| form::view(open, p)))
            .children(
                client
                    .lightbox
                    .as_ref()
                    .map(|open| lightbox::view(open, &s.images, p)),
            ),
    }
}

fn discord_color(color: u32) -> Option<Color> {
    rune::color::hex(&format!("#{color:06x}"))
}

fn avatar_color(seed: u64) -> Color {
    let hues = [25.0, 70.0, 145.0, 200.0, 260.0, 310.0];
    let index = usize::try_from(seed % 6).unwrap_or_default();
    oklch(0.62, 0.13, hues.get(index).copied().unwrap_or(260.0))
}

fn badge(count: u32, p: &crate::palette::Palette) -> El {
    let label = if count > 99 {
        "99+".to_owned()
    } else {
        count.to_string()
    };
    rune::row()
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
    el().size(size, size)
        .radius(size / 2.0)
        .fill(avatar_color(seed))
        .center()
        .child(
            text(initials)
                .font(if size >= 64.0 { TITLE } else { LABEL })
                .color(Color::WHITE),
        )
}
