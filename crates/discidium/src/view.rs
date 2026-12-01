mod chat;
mod login;
mod rail;
mod settings;
mod sidebar;

use std::sync::OnceLock;

use rune::{Color, Cx, El, col, el, oklch, text};

use crate::palette::{BODY, LABEL, Palette};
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
        Screen::Login(form) => login::view(form, p),
        Screen::Client(client) => rune::row()
            .w_full()
            .h_full()
            .fill(p.chat)
            .child(rail::view(&client.snapshot, p))
            .child(sidebar::view(client, s.platform_indicators, p))
            .child(if client.settings_open {
                settings::view(s, p)
            } else {
                chat::view(client, p)
            }),
    }
}

fn avatar_color(seed: u64) -> Color {
    let hues = [25.0, 70.0, 145.0, 200.0, 260.0, 310.0];
    let index = usize::try_from(seed % 6).unwrap_or_default();
    oklch(0.62, 0.13, hues.get(index).copied().unwrap_or(260.0))
}

fn avatar(initials: &str, seed: u64, size: f32) -> El {
    el().size(size, size)
        .radius(size / 2.0)
        .fill(avatar_color(seed))
        .center()
        .child(text(initials).font(LABEL).color(Color::WHITE))
}
