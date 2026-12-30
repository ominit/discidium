use std::time::Duration;

use discidium_core::model::Status;
use rune::{
    Align, Color, Cursor, El, Key, KeyEvent, ScrollSpec, Side, Tx, auto_grow, col, icon, row, text,
    text_input,
};

use super::super::accounts;
use super::super::controls::{
    Branch, Tone, icon_button, marked_button, menu_divider, popover, status_glyph,
};
use super::parts::{self, Skin, Stage};
use super::{TALLEST, WIDTH, describe_self};
use crate::format::status_label;
use crate::icons;
use crate::palette::{ENTRY, Palette, SMALL, TIME};
use crate::snapshot::ProfileView;
use crate::state::user_card::{LONGEST_STATUS, MENU, UserCard};
use crate::state::{ClientScreen, SettingsPage, State};

const STATUS: &str = "user-status";
const ACCOUNTS: &str = "user-accounts";
const EDIT: &str = "custom-status";
const BUBBLE: &str = "edit-custom-status";
const HOUR: u64 = 60;

const TIMES: [(&str, Option<Duration>); 6] = [
    ("For 15 minutes", Some(Duration::from_mins(15))),
    ("For 1 hour", Some(Duration::from_mins(HOUR))),
    ("For 8 hours", Some(Duration::from_mins(8 * HOUR))),
    ("For 24 hours", Some(Duration::from_mins(24 * HOUR))),
    ("For 3 days", Some(Duration::from_mins(72 * HOUR))),
    ("Forever", None),
];

const TIMED: [(Status, &str, Option<&str>); 3] = [
    (Status::Idle, "status-idle", None),
    (
        Status::Dnd,
        "status-dnd",
        Some("You won't get desktop notifications"),
    ),
    (
        Status::Invisible,
        "status-invisible",
        Some("You'll look offline"),
    ),
];

fn branch(menu: &str) -> Branch<'_> {
    Branch::new(menu, State::user_submenus)
}

pub(in crate::view) fn view(s: &State, client: &ClientScreen, p: &Palette) -> Vec<El> {
    let Some(card) = &client.user_card else {
        return Vec::new();
    };
    let mut layers = vec![whole(s, client, card, p)];
    if card.submenus.is_open(STATUS) {
        layers.push(statuses(s, client, card, p));
        let open = TIMED.iter().find(|(_, key, _)| card.submenus.is_open(key));
        layers.extend(open.map(|(status, key, _)| times(*status, key, p)));
    }
    if card.submenus.is_open(ACCOUNTS) {
        layers.push(switcher(s, p));
    }
    layers
}

fn whole(s: &State, client: &ClientScreen, card: &UserCard, p: &Palette) -> El {
    let profile = card.profile.clone().map(|mut profile| {
        describe_self(&mut profile, s, client);
        profile
    });
    let skin = profile.as_ref().map_or_else(
        || Skin::plain(p.popover),
        |profile| Skin::of(profile, p.popover),
    );
    let mut inside = col()
        .key("user-card-scroll")
        .w_full()
        .clip_corners(Stage::Card.corners())
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::default());
    let mut body = col().w_full().px(16.0).pt(12.0).pb(16.0).gap(12.0);
    if let Some(profile) = &profile {
        inside = inside.child(parts::header(
            profile,
            Stage::Card,
            skin,
            Some(bubble(profile, card, p)),
            &s.images,
            p,
        ));
        body = body
            .child(
                col()
                    .w_full()
                    .gap(4.0)
                    .child(parts::name(
                        profile,
                        Stage::Card,
                        s.settings.platform_indicators,
                        &s.images,
                        p,
                    ))
                    .child(parts::handle(profile, &s.images, p)),
            )
            .child(
                marked_button(
                    "edit-profile",
                    "Edit profile",
                    Some(&icons::PENCIL),
                    Tone::Secondary,
                    p,
                )
                .w_full()
                .on_press(|s: &mut State| s.show_settings(Some(SettingsPage::Profile))),
            );
    }
    let surface = popover("user-card", p)
        .w(WIDTH)
        .max_h(TALLEST)
        .clip_rounded(10.0)
        .role("dialog")
        .label("Your account")
        .modal(true, |s: &mut State| s.close_user_card())
        .on_escape(|s: &mut State, _tx: &mut Tx| s.step_out_of_user_card())
        .child(inside.child(body.child(group(s, client, card, profile.as_ref(), p))));
    branch(MENU)
        .track(skin.paint(surface))
        .anchored_fit("user-panel", Side::Top, Align::Start, 8.0)
}

fn bubble(profile: &ProfileView, card: &UserCard, p: &Palette) -> El {
    if let Some(edit) = &card.status_edit {
        return parts::speech(editor(edit, p), p).grow(1.0);
    }
    let (label, words) = profile.custom_status.as_deref().map_or_else(
        || {
            let hint = "Set a custom status";
            let words = row()
                .gap(6.0)
                .center_y()
                .shrink()
                .min_w(0.0)
                .child(
                    icon(&icons::PLUS, 14.0)
                        .color(p.muted)
                        .group_color(p.heading),
                )
                .child(
                    text(hint)
                        .font(SMALL.italic())
                        .color(p.muted)
                        .group_color(p.heading)
                        .truncate()
                        .shrink()
                        .min_w(0.0),
                );
            (hint.to_owned(), words)
        },
        |status| {
            (
                format!("Edit custom status: {status}"),
                parts::said(status, p),
            )
        },
    );
    let bubble = parts::speech(words, p)
        .key(BUBBLE)
        .hover_group()
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label)
        .focusable(true)
        .on_press(|s: &mut State| s.edit_custom_status());
    match &profile.custom_status {
        Some(status) => bubble.help(status.clone()),
        None => bubble,
    }
}

fn editor(edit: &rune::TextEdit, p: &Palette) -> El {
    let field = text_input(edit, SMALL)
        .key(EDIT)
        .label("Custom status")
        .placeholder("Set a custom status", p.faint)
        .color(p.text)
        .max_len(LONGEST_STATUS)
        .w_full()
        .on_edit(|s: &mut State| s.custom_status_field())
        .on_submit(|s: &mut State, tx: &mut Tx| {
            s.save_custom_status();
            tx.focus_when_shown(BUBBLE, false);
        })
        .on_input_key(|s: &mut State, event: &KeyEvent, tx: &mut Tx| {
            let cancelled = event.key == Key::Escape;
            if cancelled {
                s.cancel_custom_status();
                tx.focus_when_shown(BUBBLE, false);
            }
            cancelled
        });
    row()
        .w_full()
        .gap(4.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(auto_grow(field, 1, 3)),
        )
        .child(
            icon_button(
                "clear-custom-status",
                "Clear custom status",
                &icons::CLOSE,
                20.0,
                p,
            )
            .on_press(|s: &mut State| s.clear_custom_status()),
        )
}

pub(in crate::view) fn entry(key: &str, label: &str, p: &Palette) -> El {
    row()
        .key(key.to_owned())
        .w_full()
        .min_h(36.0)
        .px(10.0)
        .gap(10.0)
        .center_y()
        .radius(6.0)
        .hover(p.selected)
        .cursor(Cursor::Pointer)
        .role("menuitem")
        .label(label.to_owned())
        .focusable(true)
}

fn words(label: &str, hint: Option<String>, p: &Palette) -> El {
    col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(text(label.to_owned()).font(ENTRY).color(p.text).truncate())
        .children(hint.map(|hint| text(hint).font(TIME).color(p.muted).truncate()))
}

fn lit(entry: El, open: bool, p: &Palette) -> El {
    if open {
        entry.fill(p.selected).hover(Color::TRANSPARENT)
    } else {
        entry
    }
}

fn chevron(p: &Palette) -> El {
    icon(&icons::CHEVRON_RIGHT, 16.0).color(p.muted)
}

fn ending(client: &ClientScreen) -> Option<String> {
    let ends = client.session.cache().status_ends_ms()?;
    Some(client.today().until(ends))
}

fn group(
    s: &State,
    client: &ClientScreen,
    card: &UserCard,
    profile: Option<&ProfileView>,
    p: &Palette,
) -> El {
    let menu = branch(MENU);
    let status = client.session.presence().status;
    let label = status_label(status);
    let key = STATUS;
    let public = client
        .session
        .cache()
        .combined_status()
        .filter(|overall| client.online() && *overall != status && *overall != Status::Unknown)
        .map(|overall| {
            if overall == Status::Invisible {
                Status::Offline
            } else {
                overall
            }
        })
        .map(|overall| format!("Others see: {}", status_label(overall)));
    let shown = |hint: Option<String>| {
        entry(key, &format!("Status: {label}"), p)
            .min_h(40.0)
            .py(5.0)
            .child(row().w(16.0).center().child(status_glyph(status, 12.0, p)))
            .child(
                words(label, hint, p).children(
                    public
                        .as_ref()
                        .map(|text_here| text(text_here.as_str()).font(TIME).color(p.muted).wrap()),
                ),
            )
            .children((status == Status::Dnd).then(|| icon(&icons::BELL_OFF, 16.0).color(p.muted)))
    };
    let hint = if s.plugins.status_setter().is_some() {
        Some("Automatic".to_owned())
    } else {
        ending(client)
    };
    let open = card.submenus.is_open(STATUS);
    let chooser = menu.opener(STATUS, open, lit(shown(hint).child(chevron(p)), open, p));
    let open = card.submenus.is_open(ACCOUNTS);
    let accounts = menu.opener(
        ACCOUNTS,
        open,
        lit(
            entry(ACCOUNTS, "Switch accounts", p)
                .min_h(40.0)
                .child(icon(&icons::PERSON, 16.0).color(p.muted))
                .child(words("Switch accounts", None, p))
                .child(chevron(p)),
            open,
            p,
        ),
    );
    let copy = profile.map(|profile| {
        let id = profile.id;
        menu.plain(
            entry("user-copy-id", "Copy user ID", p)
                .min_h(40.0)
                .child(icon(&icons::ID, 16.0).color(p.muted))
                .child(words("Copy user ID", None, p)),
        )
        .on_press(move |s: &mut State, tx: &mut Tx| {
            tx.copy(id.to_string());
            s.close_user_card();
        })
    });
    let mut list = col()
        .key("user-rows")
        .w_full()
        .padding(4.0)
        .radius(8.0)
        .fill(p.hover)
        .role("menu")
        .label("Your account")
        .focus_group()
        .child(chooser)
        .child(menu_divider(p))
        .child(accounts);
    if let Some(copy) = copy {
        list = list.child(menu_divider(p)).child(copy);
    }
    list
}

fn statuses(s: &State, client: &ClientScreen, card: &UserCard, p: &Palette) -> El {
    let menu = branch(STATUS);
    let current = s
        .plugins
        .status_setter()
        .is_none()
        .then(|| client.session.presence().status);
    let line = |status: Status, key: &str, hint: Option<String>| {
        let label = status_label(status);
        entry(key, label, p)
            .py(6.0)
            .role("menuitemradio")
            .checked(Some(status) == current)
            .child(row().w(16.0).center().child(status_glyph(status, 12.0, p)))
            .child(words(label, hint, p))
            .children((Some(status) == current).then(|| icon(&icons::CHECK, 16.0).color(p.heading)))
    };
    let online = menu
        .plain(line(Status::Online, "status-online", None))
        .on_press(|s: &mut State| s.set_status(Status::Online, None));
    let timed = TIMED.iter().map(|(status, key, hint)| {
        let status = *status;
        let open = card.submenus.is_open(key);
        let hint = ending(client)
            .filter(|_| Some(status) == current)
            .or_else(|| hint.map(str::to_owned));
        menu.opener(
            key,
            open,
            lit(line(status, key, hint).child(chevron(p)), open, p),
        )
        .on_press(move |s: &mut State| s.set_status(status, None))
    });
    let plugins = s.plugins.status_options(&s.settings.plugins).map(|option| {
        let id = option.id.clone();
        let label = &option.plugin.about().name;
        let selected = s
            .settings
            .plugins
            .get(&id)
            .is_some_and(|plugin| !plugin.status_paused);
        menu.plain(
            entry(&format!("status-{id}"), label, p)
                .role("menuitemradio")
                .checked(selected)
                .child(
                    row()
                        .w(16.0)
                        .center()
                        .child(status_glyph(Status::Dnd, 12.0, p)),
                )
                .child(words(label, None, p))
                .children(selected.then(|| icon(&icons::CHECK, 16.0).color(p.heading))),
        )
        .on_press(move |s: &mut State| s.choose_status_plugin(Some(&id)))
    });
    menu.submenu(
        "Status",
        300.0,
        [online, menu_divider(p)]
            .into_iter()
            .chain(timed)
            .chain(plugins),
        p,
    )
}

fn times(status: Status, key: &str, p: &Palette) -> El {
    branch(key).submenu(
        &format!("{} for", status_label(status)),
        168.0,
        TIMES.iter().enumerate().map(|(index, (label, lasting))| {
            let lasting = *lasting;
            entry(&format!("{key}-{index}"), label, p)
                .child(words(label, None, p))
                .on_press(move |s: &mut State| s.set_status(status, lasting))
        }),
        p,
    )
}

fn switcher(s: &State, p: &Palette) -> El {
    let manage = entry("manage-accounts", "Manage accounts", p)
        .child(words("Manage accounts", None, p))
        .on_press(|s: &mut State| s.manage_accounts(true));
    branch(ACCOUNTS).submenu(
        "Accounts",
        250.0,
        s.accounts()
            .iter()
            .map(|account| accounts::entry(s, account, p))
            .chain([menu_divider(p), manage]),
        p,
    )
}
