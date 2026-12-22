use rune::{Color, Cursor, El, Icon, ScrollSpec, col, el, icon, row, text};

use super::controls::{Face, Tone, button, dialog, divider, face, icon_button, strong, switch};
use crate::format::masked;
use crate::icons;
use crate::palette::{BODY, NAME, Palette, SMALL, SMALL_STRONG, TITLE};
use crate::state::{ClientScreen, SettingsPage, State};

const PAGES: [(SettingsPage, &str, &str, &Icon); 4] = [
    (
        SettingsPage::Account,
        "settings-account",
        "My account",
        &icons::PERSON,
    ),
    (
        SettingsPage::Appearance,
        "settings-appearance",
        "Appearance",
        &icons::PALETTE,
    ),
    (
        SettingsPage::Notifications,
        "settings-notifications",
        "Notifications",
        &icons::BELL,
    ),
    (
        SettingsPage::Plugins,
        "settings-plugins",
        "Plugins",
        &icons::PUZZLE,
    ),
];

fn whoami(s: &State, client: &ClientScreen, p: &Palette) -> Option<El> {
    let me = client.snapshot.me.as_ref()?;
    let picture = Face {
        initials: &me.initials,
        seed: me.id.get(),
        image: me.avatar.as_deref().and_then(|url| s.images.get(url)),
        status: Some(client.session.presence().status),
    };
    let username = client.session.cache().me()?.username.clone();
    Some(
        row()
            .w_full()
            .px(10.0)
            .py(8.0)
            .mb(8.0)
            .gap(12.0)
            .center_y()
            .child(face(&picture, 40.0, p.sidebar, p))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .child(
                        text(me.name.as_str())
                            .font(NAME)
                            .color(p.heading)
                            .truncate(),
                    )
                    .child(text(username).font(SMALL).color(p.muted).truncate()),
            ),
    )
}

fn navigation(s: &State, client: &ClientScreen, current: SettingsPage, p: &Palette) -> El {
    col()
        .w(232.0)
        .h_full()
        .padding(12.0)
        .gap(2.0)
        .fill(p.sidebar)
        .children(whoami(s, client, p))
        .children(PAGES.map(|(page, key, label, glyph)| {
            let selected = page == current;
            let ink = if selected { p.heading } else { p.muted };
            row()
                .key(key)
                .w_full()
                .h(36.0)
                .px(10.0)
                .gap(10.0)
                .center_y()
                .radius(8.0)
                .fill(if selected {
                    p.selected
                } else {
                    Color::TRANSPARENT
                })
                .hover(p.hover)
                .cursor(Cursor::Pointer)
                .role("tab")
                .label(label)
                .focusable(true)
                .on_press(move |s: &mut State| s.show_settings(Some(page)))
                .child(icon(glyph, 18.0).color(ink))
                .child(text(label).font(SMALL_STRONG).color(ink))
        }))
        .child(el().py(8.0).w_full().child(divider(p)))
        .child(
            row()
                .key("logout")
                .w_full()
                .h(36.0)
                .px(10.0)
                .gap(10.0)
                .center_y()
                .radius(8.0)
                .hover(p.hover)
                .cursor(Cursor::Pointer)
                .role("button")
                .label("Log out")
                .focusable(true)
                .on_press(|s: &mut State| s.logout())
                .child(icon(&icons::LOG_OUT, 18.0).color(p.danger_text))
                .child(text("Log out").font(SMALL_STRONG).color(p.danger_text)),
        )
}

struct Toggle {
    key: &'static str,
    title: &'static str,
    detail: &'static str,
    on: bool,
}

fn toggle(item: &Toggle, p: &Palette, change: impl Fn(&mut State) + 'static) -> El {
    row()
        .w_full()
        .py(16.0)
        .gap(24.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(strong(item.title, p))
                .child(text(item.detail).font(SMALL).color(p.muted).wrap()),
        )
        .child(switch(item.key, item.title, item.on, p, change))
}

fn option(
    key: &str,
    label: &str,
    value: &str,
    p: &Palette,
    change: impl Fn(&mut State) + 'static,
) -> El {
    row()
        .w_full()
        .gap(12.0)
        .center_y()
        .child(
            text(label.to_owned())
                .font(SMALL)
                .color(p.text)
                .wrap()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(
            button(key, value, Tone::Secondary, p)
                .label(format!("{label}: {value}"))
                .on_press(change),
        )
}

fn detail(label: &str, value: String, p: &Palette) -> El {
    row()
        .w_full()
        .min_h(56.0)
        .gap(16.0)
        .center_y()
        .child(strong(label, p).grow(1.0))
        .child(text(value).font(BODY).color(p.text))
}

fn account(client: &ClientScreen, p: &Palette) -> El {
    let Some(me) = client.session.cache().me().cloned() else {
        return col();
    };
    let revealed = client.revealed_account;
    let shown = |value: &Option<String>| match value {
        Some(value) if revealed => value.clone(),
        Some(value) => masked(value),
        None => "None".to_owned(),
    };
    let mut page = col()
        .w_full()
        .child(detail("Display name", me.display_name().to_owned(), p))
        .child(divider(p))
        .child(detail("Username", me.username.clone(), p));
    if !me.bot {
        page = page
            .child(divider(p))
            .child(detail("Email", shown(&me.email), p))
            .child(divider(p))
            .child(detail("Phone number", shown(&me.phone), p))
            .child(divider(p))
            .child(detail(
                "Two-factor authentication",
                if me.mfa_enabled == Some(true) {
                    "On"
                } else {
                    "Off"
                }
                .to_owned(),
                p,
            ));
    }
    let mut actions = row().w_full().pt(16.0).gap(8.0);
    if me.email.is_some() || me.phone.is_some() {
        actions = actions.child(
            button(
                "settings-reveal",
                if revealed {
                    "Hide email and phone"
                } else {
                    "Show email and phone"
                },
                Tone::Secondary,
                p,
            )
            .on_press(|s: &mut State| s.reveal_account()),
        );
    }
    page.child(
        actions.child(
            button("settings-add-account", "Add an account", Tone::Secondary, p)
                .on_press(|s: &mut State| s.add_account()),
        ),
    )
}

fn appearance(s: &State, p: &Palette) -> El {
    col()
        .w_full()
        .child(toggle(
            &Toggle {
                key: "compact",
                title: "Compact messages",
                detail: "Puts the time and name on the same line as each message, with no avatars.",
                on: s.compact,
            },
            p,
            |s| s.toggle_compact(),
        ))
        .child(divider(p))
        .child(toggle(
            &Toggle {
                key: "show-members",
                title: "Member list",
                detail: "Shows who's in a server beside its channels.",
                on: s.show_members,
            },
            p,
            |s| s.toggle_members(),
        ))
}

fn notifications(s: &State, p: &Palette) -> El {
    toggle(
        &Toggle {
            key: "desktop-notifications",
            title: "Desktop notifications",
            detail: "Shows a notification for mentions and direct messages while you're looking at something else.",
            on: s.desktop_notifications,
        },
        p,
        |s| s.toggle_desktop_notifications(),
    )
}

fn card(item: &Toggle, gear: Option<El>, p: &Palette, change: impl Fn(&mut State) + 'static) -> El {
    col()
        .w_full()
        .min_w(0.0)
        .min_h(112.0)
        .padding(16.0)
        .gap(8.0)
        .radius(10.0)
        .fill(p.card)
        .border(1.0, p.separator)
        .child(
            row()
                .w_full()
                .min_h(28.0)
                .gap(8.0)
                .center_y()
                .child(strong(item.title, p).wrap().grow(1.0).shrink().min_w(0.0))
                .children(gear)
                .child(switch(item.key, item.title, item.on, p, change)),
        )
        .child(text(item.detail).font(SMALL).color(p.muted).wrap())
}

fn dnd_idle(s: &State, client: &ClientScreen, p: &Palette) -> El {
    const KEY: &str = "dnd-idle";
    let dnd = s.dnd_idle.settings();
    let gear = icon_button(
        "dnd-idle-options",
        "Plugin settings",
        &icons::SETTINGS,
        28.0,
        p,
    )
    .on_press(|s: &mut State| s.toggle_plugin_options(KEY));
    let mut card = card(
        &Toggle {
            key: KEY,
            title: "Do not disturb, idle when away",
            detail: "Shows Do Not Disturb while you use Discidium and Idle after you stop. Desktop notifications stay off either way.",
            on: dnd.enabled,
        },
        Some(gear),
        p,
        |s| s.toggle_dnd_idle(),
    );
    if client.open_plugin == Some(KEY) {
        card = card
            .child(divider(p))
            .child(option(
                "idle-timeout",
                "Go idle after",
                &format!("{} min", dnd.idle_after.as_secs() / 60),
                p,
                |s| s.cycle_idle_timeout(),
            ))
            .child(option(
                "idle-pushes",
                "Phone notifications while idle",
                if dnd.push_while_idle { "On" } else { "Off" },
                p,
                |s| s.toggle_idle_pushes(),
            ));
    }
    card
}

fn plugins(s: &State, client: &ClientScreen, p: &Palette) -> El {
    let cards = [
        card(
            &Toggle {
                key: "share-game",
                title: "Game activity",
                detail: "Shows the game you're playing on your profile. The controller button next to your name does the same.",
                on: s.games.sharing,
            },
            None,
            p,
            |s| s.toggle_game_activity(),
        ),
        card(
            &Toggle {
                key: "silent-typing",
                title: "Silent typing",
                detail: "Never tells others that you're typing.",
                on: s.silent_typing.is_enabled(),
            },
            None,
            p,
            |s| s.toggle_silent_typing(),
        ),
        card(
            &Toggle {
                key: "platform-indicators",
                title: "Platform indicators",
                detail: "Shows whether someone is on desktop, mobile or web next to their name.",
                on: s.platform_indicators,
            },
            None,
            p,
            |s| s.toggle_platform_indicators(),
        ),
        dnd_idle(s, client, p),
    ];
    col()
        .w_full()
        .gap(12.0)
        .auto_fit_columns(300.0)
        .children(cards)
}

pub fn view(s: &State, client: &ClientScreen, page: SettingsPage, p: &Palette) -> El {
    let title = PAGES
        .iter()
        .find(|(known, ..)| *known == page)
        .map_or("Settings", |(_, _, title, _)| *title);
    let content = match page {
        SettingsPage::Account => account(client, p),
        SettingsPage::Appearance => appearance(s, p),
        SettingsPage::Notifications => notifications(s, p),
        SettingsPage::Plugins => plugins(s, client, p),
    };
    let heading = row()
        .w_full()
        .h(52.0)
        .pl(24.0)
        .pr(10.0)
        .center_y()
        .justify_between()
        .border_sides([0.0, 0.0, 1.0, 0.0], p.separator)
        .child(text(title).font(TITLE).color(p.heading))
        .child(
            icon_button("close-settings", "Close settings", &icons::CLOSE, 34.0, p)
                .on_press(|s: &mut State| s.show_settings(None)),
        );
    let window = row()
        .w_full()
        .h_full()
        .max_w(1040.0)
        .max_h(760.0)
        .clip_rounded(12.0)
        .child(navigation(s, client, page, p))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .h_full()
                .min_h(0.0)
                .fill(p.chat)
                .child(heading)
                .child(
                    col()
                        .key("settings-page")
                        .w_full()
                        .grow(1.0)
                        .shrink()
                        .min_h(0.0)
                        .items_center()
                        .px(24.0)
                        .py(20.0)
                        .scroll(ScrollSpec::default())
                        .child(col().w_full().max_w(720.0).child(content)),
                ),
        );
    dialog(
        "settings",
        "Settings",
        p,
        |s: &mut State| s.show_settings(None),
        window,
    )
}
