use rune::{Color, Cursor, El, ScrollSpec, col, el, row, text};

use crate::palette::{BODY, NAME, Palette, SMALL, TITLE};
use crate::state::State;

pub fn view(s: &State, p: &Palette) -> El {
    let dnd = s.dnd_idle.settings();
    let mut dnd_card = card(
        p,
        "dnd-idle",
        "Do not disturb, idle when away",
        "Shows Do Not Disturb while you use Discidium and switches to Idle after you stop. Desktop notifications stay off either way.",
        dnd.enabled,
        |s: &mut State| s.toggle_dnd_idle(),
    );
    if dnd.enabled {
        dnd_card = dnd_card
            .child(option_row(
                p,
                "idle-timeout",
                "Go idle after",
                format!("{} min", dnd.idle_after.as_secs() / 60),
                |s: &mut State| s.cycle_idle_timeout(),
            ))
            .child(option_row(
                p,
                "idle-pushes",
                "Phone notifications while idle",
                if dnd.push_while_idle { "On" } else { "Off" }.to_owned(),
                |s: &mut State| s.toggle_idle_pushes(),
            ));
    }
    let content = col()
        .w_full()
        .max_w(720.0)
        .padding(24.0)
        .gap(16.0)
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .child(text("Plugins").font(TITLE).color(p.text))
                .child(
                    row()
                        .key("close-settings")
                        .h(28.0)
                        .px(12.0)
                        .center_y()
                        .radius(14.0)
                        .fill(p.input)
                        .hover(p.hover)
                        .cursor(Cursor::Pointer)
                        .role("button")
                        .label("Close plugins")
                        .focusable(true)
                        .on_press(|s: &mut State| s.toggle_settings())
                        .child(text("Close").font(SMALL).color(p.text)),
                ),
        )
        .child(card(
            p,
            "silent-typing",
            "Silent typing",
            "Never tells others that you're typing.",
            s.silent_typing.is_enabled(),
            |s: &mut State| s.toggle_silent_typing(),
        ))
        .child(dnd_card)
        .child(card(
            p,
            "share-game",
            "Share game activity",
            "Shows the game you're playing on your profile. The controller button next to your name turns it off.",
            s.games.sharing,
            |s: &mut State| s.toggle_game_activity(),
        ))
        .child(card(
            p,
            "platform-indicators",
            "Platform indicators",
            "Shows whether someone is on desktop, mobile, or web next to their name.",
            s.platform_indicators,
            |s: &mut State| s.toggle_platform_indicators(),
        ))
        .child(text("App").font(TITLE).color(p.text).mt(8.0))
        .child(card(
            p,
            "compact",
            "Compact messages",
            "Puts the time and name on the same line as each message, with no avatars.",
            s.compact,
            |s: &mut State| s.toggle_compact(),
        ))
        .child(card(
            p,
            "desktop-notifications",
            "Desktop notifications",
            "Shows a notification for mentions and direct messages while you're looking at something else.",
            s.desktop_notifications,
            |s: &mut State| s.toggle_desktop_notifications(),
        ));
    let content = content.child(
        row()
            .key("logout")
            .h(32.0)
            .px(12.0)
            .center_y()
            .self_start()
            .radius(6.0)
            .fill(p.input)
            .hover(p.hover)
            .cursor(Cursor::Pointer)
            .role("button")
            .label("Log out")
            .focusable(true)
            .on_press(|s: &mut State| s.logout())
            .child(text("Log out").font(SMALL).color(p.danger)),
    );
    col()
        .key("settings")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .fill(p.chat)
        .scroll(ScrollSpec::default())
        .child(content)
}

fn card(
    p: &Palette,
    key: &str,
    title: &str,
    description: &str,
    on: bool,
    toggle: impl Fn(&mut State) + 'static,
) -> El {
    let knob = el()
        .size(16.0, 16.0)
        .radius(8.0)
        .fill(Color::WHITE)
        .absolute(if on { 20.0 } else { 4.0 }, 4.0);
    let switch = el()
        .key(key)
        .size(40.0, 24.0)
        .radius(12.0)
        .fill(if on { p.online } else { p.faint })
        .cursor(Cursor::Pointer)
        .role("switch")
        .label(title.to_owned())
        .checked(on)
        .focusable(true)
        .on_press(toggle)
        .child(knob);
    col()
        .w_full()
        .padding(16.0)
        .gap(8.0)
        .radius(8.0)
        .fill(p.sidebar)
        .child(
            row()
                .w_full()
                .gap(16.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(4.0)
                        .child(text(title).font(NAME).color(p.text))
                        .child(text(description).font(BODY).color(p.muted).wrap()),
                )
                .child(switch),
        )
}

fn option_row(
    p: &Palette,
    key: &str,
    label: &str,
    value: String,
    change: impl Fn(&mut State) + 'static,
) -> El {
    row()
        .w_full()
        .pt(8.0)
        .center_y()
        .justify_between()
        .child(text(label).font(BODY).color(p.text))
        .child(
            row()
                .key(key)
                .h(28.0)
                .px(12.0)
                .center_y()
                .radius(6.0)
                .fill(p.input)
                .hover(p.hover)
                .cursor(Cursor::Pointer)
                .role("button")
                .label(format!("{label}: {value}"))
                .focusable(true)
                .on_press(change)
                .child(text(value).font(SMALL).color(p.text)),
        )
}
