mod code;

use rune::{Color, Cursor, El, col, el, row, text, text_input};

use crate::palette::{BODY, NAME, Palette, SMALL, TITLE};
use crate::state::{LoginForm, State};

pub fn view(form: &LoginForm, p: &Palette) -> El {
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
    let login = row()
        .key("login")
        .w_full()
        .h(40.0)
        .center()
        .radius(6.0)
        .fill(p.accent)
        .hover(p.hover)
        .press(p.selected)
        .cursor(Cursor::Pointer)
        .role("button")
        .label("Log in")
        .focusable(true)
        .on_press(|s: &mut State| s.login())
        .child(text("Log in").font(NAME).color(Color::WHITE));
    let mut card = col()
        .w(376.0)
        .gap(16.0)
        .child(text("Welcome to Discidium").font(TITLE).color(p.text))
        .child(
            text("Paste a Discord token to sign in. Discidium keeps it in your system keychain.")
                .font(BODY)
                .color(p.muted)
                .wrap(),
        )
        .child(
            text_input(&form.token, BODY)
                .single_line()
                .key("token")
                .label("Token")
                .placeholder("Token", p.faint)
                .color(p.text)
                .w_full()
                .padding(10.0)
                .radius(6.0)
                .fill(p.input)
                .on_edit(|s: &mut State| s.token_field())
                .on_submit(|s: &mut State, _tx| s.login()),
        )
        .child(bot)
        .child(login);
    if form.adding {
        card = card.child(
            row()
                .key("cancel-add")
                .w_full()
                .h(36.0)
                .center()
                .radius(6.0)
                .fill(p.input)
                .hover(p.hover)
                .cursor(Cursor::Pointer)
                .role("button")
                .label("Cancel")
                .focusable(true)
                .on_press(|s: &mut State| s.cancel_add_account())
                .child(text("Cancel").font(BODY).color(p.text)),
        );
    }
    if let Some(error) = &form.error {
        card = card.child(
            text(error.as_str())
                .key("login-error")
                .font(BODY)
                .color(p.danger)
                .wrap(),
        );
    }
    card = card.child(
        text("Using a user token in a third-party client breaks Discord's terms of service. Try it on an alt account, or use a bot.")
            .font(SMALL)
            .color(p.faint)
            .wrap(),
    );
    let mut panel = row()
        .padding(32.0)
        .gap(32.0)
        .radius(12.0)
        .fill(p.sidebar)
        .child(card);
    if let Some(code) = &form.code {
        panel = panel.child(code::view(code, p));
    }
    col().w_full().h_full().center().fill(p.rail).child(panel)
}
