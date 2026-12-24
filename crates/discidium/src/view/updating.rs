use discidium_update::{NAME, Status};
use rune::{Align, Cursor, El, Side, col, row, text};

use super::controls::{Tone, button, menu};
use crate::icons;
use crate::palette::{BODY_STRONG, LABEL, Palette, SMALL, SMALL_STRONG};
use crate::state::State;

const MOST_CHANGES: usize = 8;

pub(super) fn badge(s: &State, p: &Palette) -> Option<El> {
    if s.client()?.snapshot.required_action.is_some() {
        return None;
    }
    let good = (p.online, p.online_text);
    let (label, help, glyph, (fill, ink)) = match &s.updating.status {
        Status::Current => return None,
        Status::Ready { version, .. } => (
            "Update",
            format!("{version} is ready"),
            &icons::RELOAD,
            good,
        ),
        Status::Elsewhere { version, .. } => (
            "Update",
            format!("{version} is out"),
            &icons::DOWNLOAD,
            good,
        ),
        Status::Restarting => (
            "Updating",
            "Restarting to update".to_owned(),
            &icons::RELOAD,
            good,
        ),
        Status::Failed(_) => (
            "Update failed",
            "The update didn't install".to_owned(),
            &icons::ALERT,
            (p.danger, p.danger_text),
        ),
    };
    let strength = if s.updating.open { 0.4 } else { 0.2 };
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
            .hover(p.selected)
            .press(p.selected)
            .cursor(Cursor::Pointer)
            .role("button")
            .label(help.clone())
            .help(help)
            .focusable(true)
            .on_press(|s: &mut State| s.toggle_update_menu())
            .modal_exempt(true)
            .child(rune::icon(glyph, 14.0).color(ink))
            .child(text(label).font(LABEL).color(ink)),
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
            .anchored_fit("update", Side::Bottom, Align::Center, 8.0)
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
