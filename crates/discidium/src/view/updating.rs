use discidium_update::{NAME, Status};
use rune::{Align, Cursor, El, Side, col, el, row, text};

use super::controls::{Tone, button, menu};
use crate::icons;
use crate::palette::{BODY_STRONG, Palette, SMALL, SMALL_STRONG};
use crate::state::State;

const MOST_CHANGES: usize = 8;

pub(super) fn icon(s: &State, size: f32, p: &Palette) -> Option<El> {
    let (label, glyph, ink) = match &s.updating.status {
        Status::Current => return None,
        Status::Downloading { .. } => ("Downloading an update", &icons::DOWNLOAD, p.muted),
        Status::Ready { .. } => ("Update ready", &icons::RELOAD, p.online),
        Status::Elsewhere { .. } => ("Update available", &icons::DOWNLOAD, p.online),
        Status::Restarting => ("Restarting to update", &icons::RELOAD, p.online),
        Status::Failed(_) => ("The update didn't install", &icons::ALERT, p.danger_text),
    };
    Some(
        el().key("update")
            .size(size, size)
            .radius(8.0)
            .center()
            .hover(p.hover)
            .press(p.selected)
            .cursor(Cursor::Pointer)
            .role("button")
            .label(label)
            .help(label)
            .focusable(true)
            .on_press(|s: &mut State| s.toggle_update_menu())
            .child(rune::icon(glyph, (size * 0.62).round()).color(ink)),
    )
}

fn bar(percent: u8, p: &Palette) -> El {
    row()
        .w_full()
        .h(4.0)
        .radius(2.0)
        .fill(p.selected)
        .role("progressbar")
        .label(format!("{percent}% downloaded"))
        .child(
            el().grow(f32::from(percent))
                .h_full()
                .radius(2.0)
                .fill(p.accent),
        )
        .child(el().grow(f32::from(100_u8.saturating_sub(percent))))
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

fn news(changes: &[String], body: El, p: &Palette) -> El {
    if changes.is_empty() {
        return body;
    }
    body.child(text("What's new").font(SMALL_STRONG).color(p.muted))
        .children(
            changes
                .iter()
                .take(MOST_CHANGES)
                .map(|line| change(line, p)),
        )
}

fn restart(s: &State, label: &str, body: El, p: &Palette) -> El {
    if s.call().is_some() {
        return body.child(
            text("You can restart after your call.")
                .key("after-call")
                .font(SMALL)
                .color(p.muted)
                .wrap(),
        );
    }
    body.children(s.unsent().then(|| {
        text("Messages you haven't sent will be lost.")
            .key("unsent-warning")
            .font(SMALL)
            .color(p.danger_text)
            .wrap()
    }))
    .child(
        button("restart-to-update", label, Tone::Primary, p)
            .w_full()
            .on_press(|s: &mut State| s.restart_to_update()),
    )
}

fn details(s: &State, p: &Palette) -> El {
    let body = col().w_full().gap(10.0);
    let title = |title: String| text(title).font(BODY_STRONG).color(p.heading).wrap();
    match &s.updating.status {
        Status::Current => body,
        Status::Downloading { version, percent } => body
            .child(title(format!("Downloading {NAME} {version}")))
            .child(bar(percent.unwrap_or_default(), p)),
        Status::Ready { version, changes } => {
            let body = body.child(title(format!("{NAME} {version} is ready")));
            restart(s, "Restart to update", news(changes, body, p), p)
        }
        Status::Elsewhere { version, changes } => {
            let body = body.child(title(format!("{NAME} {version} is out")));
            news(changes, body, p)
                .child(
                    text(format!("{NAME} can't update itself in the folder it's in."))
                        .font(SMALL)
                        .color(p.muted)
                        .wrap(),
                )
                .child(
                    button("download-update", "Download", Tone::Primary, p)
                        .w_full()
                        .on_press(|s: &mut State| s.download_update()),
                )
        }
        Status::Restarting => body.child(title("Restarting to update".to_owned())),
        Status::Failed(reason) => restart(
            s,
            "Try again",
            body.child(title("The update didn't install".to_owned()))
                .child(text(reason.clone()).font(SMALL).color(p.muted).wrap()),
            p,
        ),
    }
}

pub(super) fn view(s: &State, p: &Palette) -> Option<El> {
    s.updating.open.then(|| {
        menu("update-menu", p)
            .w(280.0)
            .padding(14.0)
            .label("Update")
            .anchored("user-panel", Side::Top, Align::Start, 8.0)
            .modal(true, |s: &mut State| s.close_update_menu())
            .child(details(s, p))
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
            .child(details(s, p))
    })
}
