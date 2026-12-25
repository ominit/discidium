use std::time::Duration;

use discidium_update::{NAME, Release, Status};
use rune::{Align, Cursor, El, ScrollSpec, Side, Tx, col, el, icon, row, text};

use super::controls::{Tone, button, divider, popover, with_scroll_bar};
use crate::clock::age;
use crate::icons;
use crate::palette::{NAME as TITLE, Palette, SMALL, SMALL_STRONG, TIME};
use crate::state::{State, UpdateMenu, unix_ms};

const REST: Duration = Duration::from_millis(150);
const TALLEST: f32 = 320.0;
const WIDTH: f32 = 320.0;

pub(super) fn badge(s: &State, p: &Palette) -> Option<El> {
    if s.client()?.snapshot.required_action.is_some() {
        return None;
    }
    let good = (p.online, p.online_text);
    let (label, glyph, (fill, ink)) = match &s.updating.status {
        Status::Current => return None,
        Status::Ready { .. } => ("Update", &icons::RELOAD, good),
        Status::Elsewhere { .. } => ("Update", &icons::DOWNLOAD, good),
        Status::Restarting => ("Updating", &icons::RELOAD, good),
        Status::Failed(_) => ("Update failed", &icons::ALERT, (p.danger, p.danger_text)),
    };
    let strength = match s.updating.menu {
        UpdateMenu::Closed => 0.2,
        UpdateMenu::Peeking => 0.3,
        UpdateMenu::Open => 0.4,
    };
    let breaks = !s.updating.plugin_warnings.is_empty();
    Some(
        row()
            .key("update")
            .h(24.0)
            .pl(8.0)
            .pr(10.0)
            .gap(6.0)
            .center_y()
            .radius(12.0)
            .fill(fill.alpha(strength))
            .press(p.selected)
            .cursor(Cursor::Pointer)
            .role("button")
            .label(label)
            .focusable(true)
            .hover_delays(REST, Duration::ZERO)
            .on_hover_change(|s: &mut State, inside, _tx: &mut Tx| s.peek_at_update(inside))
            .on_press(|s: &mut State| s.toggle_update_menu())
            .modal_exempt(true)
            .child(icon(glyph, 14.0).color(ink))
            .child(text(label).font(SMALL_STRONG).color(ink))
            .children(breaks.then(|| {
                el().key("update-breaks-plugins")
                    .size(7.0, 7.0)
                    .radius(3.5)
                    .fill(p.danger_text)
            })),
    )
}

fn change(line: &str, p: &Palette) -> El {
    row()
        .w_full()
        .gap(8.0)
        .child(text("\u{2022}").font(SMALL).color(p.faint))
        .child(
            text(line.to_owned())
                .font(SMALL)
                .color(p.text)
                .wrap()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
}

fn title(value: &str, p: &Palette) -> El {
    text(value.to_owned()).font(TITLE).color(p.heading).wrap()
}

fn release(release: &Release, p: &Palette) -> El {
    let published = release
        .published_ms
        .map(|at| text(age(at, unix_ms())).font(TIME).color(p.faint));
    col()
        .w_full()
        .gap(6.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(title(&release.version, p))
                .children(published),
        )
        .children(release.changes.iter().map(|line| change(line, p)))
}

fn news(releases: &[Release], p: &Palette) -> El {
    with_scroll_bar(
        col()
            .key("update-news")
            .w_full()
            .max_h(TALLEST)
            .gap(14.0)
            .scroll(ScrollSpec::default())
            .children(releases.iter().map(|entry| release(entry, p))),
        p,
    )
}

fn plugins(s: &State, p: &Palette) -> Option<El> {
    let warnings = &s.updating.plugin_warnings;
    (!warnings.is_empty()).then(|| {
        let rows = warnings.iter().enumerate().map(|(index, warning)| {
            row()
                .key(format!("plugin-warning-{index}"))
                .w_full()
                .gap(8.0)
                .center_y()
                .child(icon(&icons::PUZZLE, 14.0).color(p.muted))
                .child(
                    text(warning.plugin.clone())
                        .font(SMALL_STRONG)
                        .color(p.heading)
                        .truncate()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                )
                .child(
                    text(warning.trouble.clone())
                        .font(TIME)
                        .color(p.danger_text),
                )
        });
        col().w_full().gap(10.0).child(divider(p)).children(rows)
    })
}

fn details(s: &State, p: &Palette, asking: bool) -> El {
    let body = col().w_full().gap(12.0);
    let act = |key: &str, label: &str, act: fn(&mut State)| {
        asking.then(|| button(key, label, Tone::Primary, p).w_full().on_press(act))
    };
    let restart = |label| act("restart-to-update", label, State::restart_to_update);
    match &s.updating.status {
        Status::Current => body,
        Status::Ready { news: releases, .. } => body
            .child(news(releases, p))
            .children(plugins(s, p))
            .children(restart("Restart and update")),
        Status::Elsewhere { news: releases, .. } => body.child(news(releases, p)).children(
            act("download-update", "Download", State::download_update).map(|button| {
                button.help(format!("{NAME} can't update itself in the folder it's in"))
            }),
        ),
        Status::Restarting => body.child(title("Restarting to update", p)),
        Status::Failed(reason) => body
            .child(title("The update didn't install", p))
            .child(text(reason.clone()).font(SMALL).color(p.muted).wrap())
            .children(restart("Try again")),
    }
}

pub(super) fn view(s: &State, p: &Palette) -> Option<El> {
    let open = match s.updating.menu {
        UpdateMenu::Closed => return None,
        UpdateMenu::Peeking => false,
        UpdateMenu::Open => true,
    };
    let menu = popover("update-menu", p)
        .w(WIDTH)
        .padding(14.0)
        .label("Update")
        .anchored_fit("update", Side::Bottom, Align::Center, 8.0)
        .child(details(s, p, open));
    Some(if open {
        menu.role("menu")
            .modal(true, |s: &mut State| s.close_update_menu())
    } else {
        menu
    })
}

pub(super) fn card(s: &State, p: &Palette) -> Option<El> {
    (s.updating.status != Status::Current).then(|| {
        col()
            .key("update-card")
            .w(376.0)
            .padding(16.0)
            .radius(12.0)
            .fill(p.card)
            .child(details(s, p, true))
    })
}
