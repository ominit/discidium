use rune::{Align, El, Tx, col, el, icon, row, text};

use super::controls::{Tone, button, open_url, spinner};
use crate::icons;
use crate::palette::{BODY, HEADLINE, Palette, SMALL};
use crate::state::State;

const DISCORD: &str = "https://discord.com/app";

fn explain(action: &str) -> (&'static str, &'static str) {
    if action == "AGREEMENTS" {
        return (
            "Discord updated its terms",
            "Read and accept them on Discord before you can use this account again.",
        );
    }
    if action == "REQUIRE_CAPTCHA" {
        return (
            "Discord wants to check that you're human",
            "Solve the CAPTCHA on Discord to unlock this account.",
        );
    }
    match (action.contains("PHONE"), action.contains("EMAIL")) {
        (true, true) => (
            "Discord locked this account",
            "Verify your email address or phone number on Discord to unlock it. Until then Discord refuses to load or send messages.",
        ),
        (true, false) => (
            "Discord locked this account",
            "Verify a phone number on Discord to unlock it. Until then Discord refuses to load or send messages.",
        ),
        (false, true) => (
            "Discord locked this account",
            "Verify your email address on Discord to unlock it. Until then Discord refuses to load or send messages.",
        ),
        (false, false) => (
            "This account needs your attention",
            "Open Discord and follow what it asks for. Until then it refuses to load or send messages.",
        ),
    }
}

pub(super) fn view(action: &str, update: Option<El>, p: &Palette) -> El {
    let (title, detail) = explain(action);
    col()
        .key("locked")
        .w_full()
        .h_full()
        .center()
        .gap(32.0)
        .fill(p.rail)
        .child(
            col()
                .w(440.0)
                .items_center()
                .gap(12.0)
                .child(
                    el().size(72.0, 72.0)
                        .radius(36.0)
                        .center()
                        .fill(p.card)
                        .mb(8.0)
                        .child(icon(&icons::SHIELD, 32.0).color(p.idle)),
                )
                .child(text(title).font(HEADLINE).color(p.heading))
                .child(
                    text(detail)
                        .font(BODY)
                        .color(p.muted)
                        .wrap()
                        .align(Align::Center),
                )
                .child(
                    row()
                        .gap(8.0)
                        .mt(12.0)
                        .child(
                            button("locked-open", "Open Discord", Tone::Primary, p)
                                .on_press(|_s: &mut State, tx: &mut Tx| open_url(DISCORD, tx)),
                        )
                        .child(
                            button("logout", "Log out", Tone::Secondary, p)
                                .on_press(|s: &mut State| s.logout()),
                        ),
                )
                .child(
                    row()
                        .gap(8.0)
                        .mt(12.0)
                        .center_y()
                        .child(spinner(14.0, p))
                        .child(
                            text("Discidium continues on its own once that's done.")
                                .font(SMALL)
                                .color(p.faint),
                        ),
                ),
        )
        .children(update)
}
