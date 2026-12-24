use rune::{Color, Cursor, El, Icon, ScrollSpec, col, el, icon, row, text};

mod voice;

use super::controls::{Face, Tone, button, dialog, divider, face, icon_button, strong, switch};
use crate::format::masked;
use crate::icons;
use crate::palette::{BODY, NAME, Palette, SMALL, SMALL_STRONG, TIME, TITLE};
use crate::settings::Settings;
use crate::state::{ClientScreen, SettingsPage, State};

const PAGES: [(SettingsPage, &str, &str, &Icon); 7] = [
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
        SettingsPage::Messages,
        "settings-messages",
        "Messages",
        &icons::CHAT,
    ),
    (
        SettingsPage::Voice,
        "settings-voice",
        "Voice",
        &icons::MICROPHONE,
    ),
    (
        SettingsPage::Activity,
        "settings-activity",
        "Game activity",
        &icons::CONSOLE,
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
        .child(el().grow(1.0))
        .child(
            text(format!(
                "{} {}",
                discidium_update::NAME,
                discidium_update::VERSION
            ))
            .key("version")
            .font(TIME)
            .color(p.faint)
            .px(10.0),
        )
}

struct Toggle {
    key: &'static str,
    title: &'static str,
    detail: &'static str,
    field: fn(&mut Settings) -> &mut bool,
}

const APPEARANCE: [Toggle; 5] = [
    Toggle {
        key: "compact",
        title: "Compact messages",
        detail: "Puts the time and name on the same line as each message, with no avatars.",
        field: |s| &mut s.compact,
    },
    Toggle {
        key: "member-counts",
        title: "Member counts",
        detail: "Shows how many people are online and in the server, above the member list.",
        field: |s| &mut s.member_counts,
    },
    Toggle {
        key: "role-colors",
        title: "Role colors everywhere",
        detail: "Colors mentions of people and the headings in the member list by role.",
        field: |s| &mut s.role_colors,
    },
    Toggle {
        key: "platform-indicators",
        title: "Platform indicators",
        detail: "Shows whether someone is on desktop, mobile or web next to their name.",
        field: |s| &mut s.platform_indicators,
    },
    Toggle {
        key: "who-reacted",
        title: "Who reacted",
        detail: "Shows the avatars of people who reacted. Asks Discord for each reaction on screen, which its own app doesn't do.",
        field: |s| &mut s.who_reacted,
    },
];

const MESSAGES: [Toggle; 4] = [
    Toggle {
        key: "reply-pings",
        title: "Mention people when you reply",
        detail: "Sets where the @ switch starts. You can still change it for each reply.",
        field: |s| &mut s.reply_pings,
    },
    Toggle {
        key: "typing-switch",
        title: "Typing button",
        detail: "Adds a button to the message bar that hides or shows that you're typing.",
        field: |s| &mut s.typing_button,
    },
    Toggle {
        key: "clean-links",
        title: "Remove tracking from links",
        detail: "Cleans links when you send or edit a message. Downloads its rules from the ClearURLs project on GitHub.",
        field: |s| &mut s.clean_links,
    },
    Toggle {
        key: "hide-file-names",
        title: "Hide file names",
        detail: "Gives attachments a random name. You can switch it off for each file before sending.",
        field: |s| &mut s.hide_file_names,
    },
];

const ACTIVITY: [Toggle; 2] = [
    Toggle {
        key: "share-games",
        title: "Share the game you're playing",
        detail: "Shows the game on your profile while it runs.",
        field: |s| &mut s.share_games,
    },
    Toggle {
        key: "game-button",
        title: "Controller button",
        detail: "Adds a button next to your name that turns sharing on or off.",
        field: |s| &mut s.game_button,
    },
];

const NOTIFICATIONS: [Toggle; 1] = [Toggle {
    key: "desktop-notifications",
    title: "Desktop notifications",
    detail: "Shows a notification for mentions and direct messages while you're looking at something else.",
    field: |s| &mut s.desktop_notifications,
}];

fn setting_switch(s: &State, item: &Toggle, p: &Palette) -> El {
    let field = item.field;
    let on = *field(&mut s.settings.clone());
    switch(item.key, item.title, on, p, move |s: &mut State| {
        s.change_settings(|settings| {
            let value = field(settings);
            *value = !*value;
        });
    })
}

fn toggle(s: &State, item: &Toggle, p: &Palette) -> El {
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
        .child(setting_switch(s, item, p))
}

fn toggles(s: &State, items: &[Toggle], p: &Palette) -> El {
    let mut page = col().w_full();
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            page = page.child(divider(p));
        }
        page = page.child(toggle(s, item, p));
    }
    page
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

const DND_IDLE: Toggle = Toggle {
    key: "dnd-idle",
    title: "Do not disturb, idle when away",
    detail: "Shows Do Not Disturb while you use Discidium and Idle after you stop. Desktop notifications stay off either way.",
    field: |s| &mut s.dnd_idle,
};

fn dnd_idle(s: &State, client: &ClientScreen, p: &Palette) -> El {
    let gear = icon_button(
        "dnd-idle-options",
        "Plugin settings",
        &icons::SETTINGS,
        28.0,
        p,
    )
    .on_press(|s: &mut State| s.toggle_plugin_options(DND_IDLE.key));
    let mut card = col()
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
                .child(
                    strong(DND_IDLE.title, p)
                        .wrap()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                )
                .child(gear)
                .child(setting_switch(s, &DND_IDLE, p)),
        )
        .child(text(DND_IDLE.detail).font(SMALL).color(p.muted).wrap());
    if client.open_plugin == Some(DND_IDLE.key) {
        card = card
            .child(divider(p))
            .child(option(
                "idle-timeout",
                "Go idle after",
                &format!("{} min", s.settings.idle_minutes),
                p,
                |s| s.cycle_idle_timeout(),
            ))
            .child(option(
                "idle-pushes",
                "Phone notifications while idle",
                if s.settings.push_while_idle {
                    "On"
                } else {
                    "Off"
                },
                p,
                |s| {
                    s.change_settings(|settings| {
                        settings.push_while_idle = !settings.push_while_idle;
                    });
                },
            ));
    }
    card
}

fn plugins(s: &State, client: &ClientScreen, p: &Palette) -> El {
    col()
        .w_full()
        .gap(12.0)
        .auto_fit_columns(300.0)
        .child(dnd_idle(s, client, p))
}

pub fn view(s: &State, client: &ClientScreen, page: SettingsPage, p: &Palette) -> El {
    let title = PAGES
        .iter()
        .find(|(known, ..)| *known == page)
        .map_or("Settings", |(_, _, title, _)| *title);
    let content = match page {
        SettingsPage::Account => account(client, p),
        SettingsPage::Appearance => toggles(s, &APPEARANCE, p),
        SettingsPage::Messages => toggles(s, &MESSAGES, p),
        SettingsPage::Voice => voice::view(s, p),
        SettingsPage::Activity => toggles(s, &ACTIVITY, p),
        SettingsPage::Notifications => toggles(s, &NOTIFICATIONS, p),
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
