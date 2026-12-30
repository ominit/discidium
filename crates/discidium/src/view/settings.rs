use rune::{Cursor, El, Icon, col, el, icon, row, text};

mod plugins;
mod profile;
mod shortcuts;
mod startup;
mod voice;

use super::controls::{Face, Tone, button, divider, face, radio, section, strong, switch};
use super::window::{self, Window, tab};
use crate::clock::{TimeFormat, Today};
use crate::format::masked;
use crate::icons;
use crate::palette::{BODY, NAME, Palette, SMALL, SMALL_STRONG, TIME};
use crate::settings::Settings;
use crate::state::{ClientScreen, SettingsPage, State, unix_ms};

const PAGES: [(SettingsPage, &str, &str, &Icon); 10] = [
    (
        SettingsPage::Account,
        "settings-account",
        "My account",
        &icons::PERSON,
    ),
    (
        SettingsPage::Profile,
        "settings-profile",
        "Profile",
        &icons::ID,
    ),
    (
        SettingsPage::Appearance,
        "settings-appearance",
        "Appearance",
        &icons::PALETTE,
    ),
    (
        SettingsPage::Startup,
        "settings-startup",
        "Startup",
        &icons::POWER,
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
        SettingsPage::Shortcuts,
        "settings-shortcuts",
        "Keyboard shortcuts",
        &icons::KEYBOARD,
    ),
    (
        SettingsPage::Activity,
        "settings-activity",
        "Activity",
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
    let username = client.session.cache().me()?.handle();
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
    let list = window::navigation(p)
        .scroll(rune::ScrollSpec::default())
        .children(whoami(s, client, p))
        .children(PAGES.map(|(page, key, label, glyph)| {
            tab(key, label, glyph, page == current, p)
                .on_press(move |s: &mut State| s.show_settings(Some(page)))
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
        );
    super::controls::side_list(list, p)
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
        key: "media-links",
        title: "Links above pictures and GIFs",
        detail: "Keeps showing the link when a message is only a link to a picture or a GIF.",
        field: |s| &mut s.media_links,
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
        key: "hide-file-names",
        title: "Hide file names",
        detail: "Gives new attachments a random name. You can change it for each file before sending.",
        field: |s| &mut s.hide_file_names,
    },
    Toggle {
        key: "spellcheck",
        title: "Check spelling",
        detail: "Underlines misspelled words in red as you type. Right-click one for suggestions.",
        field: |s| &mut s.spellcheck,
    },
];

const ACTIVITY: [Toggle; 3] = [
    Toggle {
        key: "share-games",
        title: "Share the game you're playing",
        detail: "Shows the game on your profile. When off, Discidium still detects games locally.",
        field: |s| &mut s.share_games,
    },
    Toggle {
        key: "game-button",
        title: "Controller button",
        detail: "Adds a button next to your name that turns sharing on or off.",
        field: |s| &mut s.game_button,
    },
    Toggle {
        key: "show-music",
        title: "Show now playing",
        detail: "See the current track above your account. This doesn't change what you share on Discord.",
        field: |s| &mut s.show_music,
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

fn time_format(s: &State, p: &Palette) -> El {
    let now = unix_ms();
    let choices = [
        ("time-system", "Same as the system", TimeFormat::System),
        ("time-12", "12-hour", TimeFormat::TwelveHours),
        ("time-24", "24-hour", TimeFormat::TwentyFourHours),
    ];
    col()
        .w_full()
        .pt(8.0)
        .pb(8.0)
        .role("radiogroup")
        .label("Time format")
        .child(section("Time format", p))
        .children(choices.map(|(key, name, format)| {
            let clock = Today::now(format.hours(s.system_hours.get())).clock(now);
            let chosen = s.settings.time_format == format;
            radio(key, &format!("{name} ({clock})"), chosen, p).on_press(move |s: &mut State| {
                s.change_settings(|settings| settings.time_format = format);
            })
        }))
}

fn appearance(s: &State, p: &Palette) -> El {
    col()
        .w_full()
        .child(time_format(s, p))
        .child(divider(p))
        .child(toggles(s, &APPEARANCE, p))
}

fn messages(s: &State, p: &Palette) -> El {
    let missing = s.settings.spellcheck && crate::spelling::needs_dictionary();
    toggles(s, &MESSAGES, p).children(missing.then(|| dictionary_note(p)))
}

fn dictionary_note(p: &Palette) -> El {
    row()
        .key("needs-dictionary")
        .w_full()
        .px(14.0)
        .py(12.0)
        .gap(12.0)
        .center_y()
        .radius(8.0)
        .fill(p.card)
        .child(icon(&icons::ALERT, 18.0).color(p.muted))
        .child(
            text(
                "There's no spelling dictionary for your language. Install one from your package \
                 manager, such as hunspell-en-us, then restart Discidium.",
            )
            .font(SMALL)
            .color(p.text)
            .wrap()
            .grow(1.0)
            .shrink()
            .min_w(0.0),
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
        None if client.using_saved_account() => "Unavailable offline".to_owned(),
        None => "None".to_owned(),
    };
    let mut page = col()
        .w_full()
        .child(detail("Display name", me.display_name().to_owned(), p))
        .child(divider(p))
        .child(detail("Username", me.handle(), p));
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

pub fn view(s: &State, client: &ClientScreen, page: SettingsPage, p: &Palette) -> El {
    let title = PAGES
        .iter()
        .find(|(known, ..)| *known == page)
        .map_or("Settings", |(_, _, title, _)| *title);
    let content = match page {
        SettingsPage::Account => account(client, p),
        SettingsPage::Profile => profile::view(s, client, p),
        SettingsPage::Appearance => appearance(s, p),
        SettingsPage::Startup => startup::view(s, client, p),
        SettingsPage::Messages => messages(s, p),
        SettingsPage::Voice => voice::view(s, p),
        SettingsPage::Shortcuts => shortcuts::view(s, client, p),
        SettingsPage::Activity => toggles(s, &ACTIVITY, p),
        SettingsPage::Notifications => toggles(s, &NOTIFICATIONS, p),
        SettingsPage::Plugins => plugins::view(s, client, p),
    };
    window::view(
        &Window {
            key: "settings",
            label: "Settings",
            title,
        },
        navigation(s, client, page, p),
        content,
        (page == SettingsPage::Profile)
            .then(|| profile::actions(client, p))
            .flatten(),
        p,
        |s: &mut State| s.show_settings(None),
    )
}
