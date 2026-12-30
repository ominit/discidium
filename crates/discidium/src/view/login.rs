mod code;

use discidium_core::http::MfaMethod;
use rune::{Color, Cursor, El, TextEdit, col, el, row, text, text_input};

use crate::palette::{BODY, HEADLINE, LABEL, NAME, Palette, SMALL};
use crate::state::{LoginForm, SecondStep, SignIn, State};

pub fn view(
    form: &LoginForm,
    can_use_password: bool,
    can_cancel: bool,
    update: Option<El>,
    p: &Palette,
) -> El {
    let mut card = col().w(376.0).gap(16.0);
    card = match (&form.second, form.method) {
        (Some(second), SignIn::Password) => second_step(card, form, second, p),
        (None, SignIn::Password) => password(card, form, p),
        (_, SignIn::Token) => token(card, form, can_use_password, p),
    };
    if form.captcha.is_some() {
        card = card.child(captcha(p));
    }
    if let Some(error) = &form.error {
        card = card.child(
            text(error.as_str())
                .key("login-error")
                .font(BODY)
                .color(p.danger_text)
                .wrap(),
        );
    }
    if can_cancel {
        card = card.child(
            quiet_button("cancel-add", "Cancel", p)
                .on_press(|s: &mut State| s.cancel_add_account()),
        );
    }
    card = card.child(
        text("Third-party clients break Discord's TOS.")
            .font(SMALL)
            .color(p.faint)
            .wrap(),
    );
    let mut panel = row()
        .padding(32.0)
        .gap(32.0)
        .radius(12.0)
        .fill(p.card)
        .child(card);
    if let Some(code) = &form.code {
        panel = panel.child(code::view(code, p));
    }
    col()
        .w_full()
        .h_full()
        .center()
        .gap(16.0)
        .fill(p.rail)
        .child(panel)
        .children(update)
}

fn password(card: El, form: &LoginForm, p: &Palette) -> El {
    card.child(text("Welcome to Discidium").font(HEADLINE).color(p.heading))
        .child(labeled(
            "login-name-row",
            "Email or phone number",
            field(&form.login, "login-name", "Email or phone number", p)
                .on_edit(|s: &mut State| s.login_field())
                .on_submit(|s: &mut State, tx| {
                    if s.password_field().text.is_empty() {
                        tx.focus("password", false);
                    } else {
                        s.login();
                    }
                }),
            p,
        ))
        .child(labeled(
            "password-row",
            "Password",
            field(&form.password, "password", "Password", p)
                .on_edit(|s: &mut State| s.password_field())
                .on_submit(|s: &mut State, _tx| s.login()),
            p,
        ))
        .child(submit(form.busy(), p))
        .child(
            link("use-token", "Log in with a token instead", p)
                .on_press(|s: &mut State| s.use_sign_in(SignIn::Token)),
        )
}

fn second_step(card: El, form: &LoginForm, second: &SecondStep, p: &Palette) -> El {
    let hint = match (second.method, &second.phone) {
        (MfaMethod::Totp, _) => "Enter the 6-digit code from your authenticator app.".to_owned(),
        (MfaMethod::Backup, _) => "Enter one of your backup codes.".to_owned(),
        (MfaMethod::Sms, Some(phone)) => format!("Enter the code we texted to {phone}."),
        (MfaMethod::Sms, None) => "Get a code by text message, then enter it here.".to_owned(),
    };
    let mut card = card
        .child(text("Two-factor login").font(HEADLINE).color(p.heading))
        .child(
            text(hint)
                .key("second-hint")
                .font(BODY)
                .color(p.muted)
                .wrap(),
        );
    if second.method == MfaMethod::Sms {
        let label = if second.phone.is_some() {
            "Text me another code"
        } else {
            "Text me a code"
        };
        card = card.child(
            quiet_button("text-code", label, p).on_press(|s: &mut State| s.text_login_code()),
        );
    }
    card = card
        .child(
            field(&second.code, "second-code", "Code", p)
                .on_edit(|s: &mut State| s.second_code_field())
                .on_submit(|s: &mut State, _tx| s.login()),
        )
        .child(submit(form.busy(), p));
    for method in &second.factor.methods {
        let method = *method;
        if method == second.method {
            continue;
        }
        let (key, label) = match method {
            MfaMethod::Totp => ("use-totp", "Use my authenticator app"),
            MfaMethod::Sms => ("use-sms", "Use a text message"),
            MfaMethod::Backup => ("use-backup", "Use a backup code"),
        };
        card = card
            .child(link(key, label, p).on_press(move |s: &mut State| s.use_second_factor(method)));
    }
    card.child(link("leave-second", "Go back", p).on_press(|s: &mut State| s.leave_second_step()))
}

fn token(card: El, form: &LoginForm, can_use_password: bool, p: &Palette) -> El {
    let checkbox = el()
        .size(18.0, 18.0)
        .radius(4.0)
        .border(2.0, if form.bot { p.accent } else { p.muted })
        .fill(if form.bot {
            p.accent
        } else {
            Color::TRANSPARENT
        });
    let bot = row()
        .key("bot-toggle")
        .gap(8.0)
        .center_y()
        .cursor(Cursor::Pointer)
        .role("checkbox")
        .label("Bot account")
        .checked(form.bot)
        .focusable(true)
        .on_press(|s: &mut State| s.toggle_bot())
        .child(checkbox)
        .child(text("This is a bot token").font(BODY).color(p.text));
    let card = card
        .child(text("Welcome to Discidium").font(HEADLINE).color(p.heading))
        .child(
            text("Paste a Discord token to log in. Discidium keeps it in your system keychain.")
                .font(BODY)
                .color(p.muted)
                .wrap(),
        )
        .child(
            field(&form.token, "token", "Token", p)
                .placeholder("Token", p.faint)
                .on_edit(|s: &mut State| s.token_field())
                .on_submit(|s: &mut State, _tx| s.login()),
        )
        .child(bot)
        .child(submit(false, p));
    if can_use_password {
        card.child(
            link("use-password", "Log in with a password instead", p)
                .on_press(|s: &mut State| s.use_sign_in(SignIn::Password)),
        )
    } else {
        card
    }
}

fn captcha(p: &Palette) -> El {
    col()
        .key("captcha")
        .w_full()
        .gap(8.0)
        .child(
            text("Finish the CAPTCHA in your browser. Discidium continues on its own after that.")
                .font(BODY)
                .color(p.text)
                .wrap(),
        )
        .child(
            row()
                .gap(16.0)
                .child(
                    link("reopen-captcha", "Open it again", p)
                        .on_press(|s: &mut State| s.reopen_captcha()),
                )
                .child(
                    link("cancel-captcha", "Cancel", p)
                        .on_press(|s: &mut State| s.cancel_captcha()),
                ),
        )
}

fn labeled(key: &'static str, label: &str, input: El, p: &Palette) -> El {
    col()
        .key(key)
        .w_full()
        .gap(6.0)
        .child(text(label.to_owned()).font(LABEL).color(p.muted))
        .child(input)
}

fn field(edit: &TextEdit, key: &'static str, label: &'static str, p: &Palette) -> El {
    text_input(edit, BODY)
        .single_line()
        .key(key)
        .label(label)
        .color(p.text)
        .w_full()
        .padding(10.0)
        .radius(6.0)
        .fill(p.chat)
        .border(1.0, p.outline)
}

fn submit(busy: bool, p: &Palette) -> El {
    let label = if busy { "Logging in" } else { "Log in" };
    row()
        .key("login")
        .w_full()
        .h(40.0)
        .center()
        .radius(6.0)
        .fill(if busy { p.input } else { p.accent })
        .hover(p.hover)
        .press(p.selected)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label)
        .focusable(true)
        .on_press(|s: &mut State| s.login())
        .child(text(label).font(NAME).color(Color::WHITE))
}

fn quiet_button(key: &'static str, label: &'static str, p: &Palette) -> El {
    row()
        .key(key)
        .w_full()
        .h(36.0)
        .center()
        .radius(6.0)
        .fill(p.input)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label)
        .focusable(true)
        .child(text(label).font(BODY).color(p.text))
}

fn link(key: &'static str, label: &'static str, p: &Palette) -> El {
    row()
        .key(key)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label)
        .focusable(true)
        .child(text(label).font(BODY).color(p.link))
}
