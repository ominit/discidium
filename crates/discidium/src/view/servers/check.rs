use discidium_core::http::CheckMethod;
use rune::{El, row, text};

use super::{card, heading, input};
use crate::palette::{BODY, Palette, SMALL};
use crate::state::State;
use crate::state::servers::{CheckDialog, Field};
use crate::view::controls::{Tone, button, dialog, spinner, text_button};

fn hint(check: &CheckDialog) -> String {
    match (check.method, &check.phone) {
        (Some(CheckMethod::Totp), _) => {
            "Enter the 6-digit code from your authenticator app.".to_owned()
        }
        (Some(CheckMethod::Backup), _) => "Enter one of your backup codes.".to_owned(),
        (Some(CheckMethod::Password), _) => "Enter your password.".to_owned(),
        (Some(CheckMethod::Sms), Some(phone)) => format!("Enter the code we texted to {phone}."),
        (Some(CheckMethod::Sms), None) => {
            "Get a code by text message, then enter it here.".to_owned()
        }
        (None, _) => "This account only accepts a security key, which Discidium can't use yet. Do this in the official Discord app instead.".to_owned(),
    }
}

pub(super) fn view(check: &CheckDialog, p: &Palette) -> El {
    let label = if check.method == Some(CheckMethod::Password) {
        "Password"
    } else {
        "Code"
    };
    let mut body = card().child(heading("Confirm it's you", p)).child(
        text(format!(
            "Discord asks for this before you can {}. {}",
            check.request.action,
            hint(check)
        ))
        .font(BODY)
        .color(p.muted)
        .wrap(),
    );
    if check.method == Some(CheckMethod::Sms) {
        body = body.child(
            row().child(
                button("check-text", "Text me a code", Tone::Secondary, p)
                    .on_press(|s: &mut State| s.text_check_code()),
            ),
        );
    }
    if check.method.is_some() {
        body = body.child(
            input(&check.code, "check-code", label, label, Field::CheckCode, p)
                .on_submit(|s: &mut State, _tx| s.submit_check()),
        );
    }
    for method in &check.request.check.methods {
        let method = *method;
        if Some(method) == check.method {
            continue;
        }
        let label = match method {
            CheckMethod::Totp => "Use my authenticator app",
            CheckMethod::Sms => "Use a text message",
            CheckMethod::Backup => "Use a backup code",
            CheckMethod::Password => "Use my password",
        };
        body = body.child(
            row().child(
                text_button(format!("check-use-{}", method.name()), label, p)
                    .on_press(move |s: &mut State| s.use_check(method)),
            ),
        );
    }
    let body = body
        .children(check.error.as_ref().map(|error| {
            text(error.as_str())
                .key("check-error")
                .font(SMALL)
                .color(p.danger_text)
                .wrap()
        }))
        .child(
            row()
                .key("check-footer")
                .w_full()
                .gap(8.0)
                .center_y()
                .justify_end()
                .children(check.busy.then(|| spinner(18.0, p)))
                .child(
                    button("check-cancel", "Cancel", Tone::Secondary, p)
                        .on_press(|s: &mut State| s.cancel_check()),
                )
                .children(check.method.is_some().then(|| {
                    button("check-submit", "Confirm", Tone::Primary, p)
                        .preserve_focus_on_press(true)
                        .on_press(|s: &mut State| s.submit_check())
                })),
        );
    dialog(
        "check-dialog",
        "Confirm it's you",
        p,
        |s: &mut State| s.cancel_check(),
        body,
    )
}
