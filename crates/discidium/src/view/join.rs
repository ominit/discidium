use rune::{Color, Cursor, El, col, oklcha, row, text, text_input};

use crate::palette::{BODY, Palette, SMALL, TITLE};
use crate::state::{JoinDialog, State};

fn button(key: &str, label: &str, fill: Color, p: &Palette) -> El {
    row()
        .key(key.to_owned())
        .h(34.0)
        .px(14.0)
        .center()
        .radius(4.0)
        .fill(fill)
        .hover(p.hover)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .child(text(label.to_owned()).font(SMALL).color(Color::WHITE))
}

pub fn view(join: &JoinDialog, p: &Palette) -> El {
    let mut card = col()
        .key("join-dialog")
        .w(420.0)
        .padding(20.0)
        .gap(12.0)
        .radius(8.0)
        .fill(p.chat)
        .child(text("Join a server").font(TITLE).color(p.text))
        .child(
            text("Paste an invite link or code.")
                .font(SMALL)
                .color(p.muted),
        )
        .child(
            text_input(&join.field, BODY)
                .key("join-field")
                .placeholder("https://discord.gg/example", p.faint)
                .color(p.text)
                .w_full()
                .padding(10.0)
                .radius(4.0)
                .fill(p.rail)
                .on_edit(|s: &mut State| s.join_field())
                .on_submit(|s: &mut State, _tx| s.submit_join()),
        );
    if let Some(error) = &join.error {
        card = card.child(text(error.as_str()).font(SMALL).color(p.danger));
    }
    card = card.child(
        row()
            .w_full()
            .gap(8.0)
            .justify_end()
            .child(
                button("join-cancel", "Cancel", p.sidebar, p)
                    .on_press(|s: &mut State| s.close_join()),
            )
            .child(
                button("join-submit", "Join", p.accent, p)
                    .on_press(|s: &mut State| s.submit_join()),
            ),
    );
    col()
        .key("join-overlay")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .fill(oklcha(0.1, 0.0, 0.0, 0.7))
        .role("dialog")
        .label("Join a server")
        .modal(true, |s: &mut State| s.close_join())
        .child(card)
}
