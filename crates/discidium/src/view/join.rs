use rune::{El, col, el, row, text, text_input};

use super::controls::{Tone, button, dialog, note, text_button};
use crate::palette::{BODY, Palette, SMALL, TITLE};
use crate::state::{JoinDialog, State};

pub fn view(join: &JoinDialog, p: &Palette) -> El {
    let card = col()
        .w(440.0)
        .padding(20.0)
        .gap(6.0)
        .child(text("Join a server").font(TITLE).color(p.heading))
        .child(note("Paste an invite link or its code.", p))
        .child(
            text_input(&join.field, BODY)
                .single_line()
                .key("join-field")
                .label("Invite link")
                .placeholder("https://discord.gg/example", p.faint)
                .color(p.text)
                .w_full()
                .mt(10.0)
                .padding(12.0)
                .radius(8.0)
                .fill(p.chat)
                .border(1.0, p.outline)
                .on_edit(|s: &mut State| s.join_field())
                .on_submit(|s: &mut State, _tx| s.submit_join()),
        )
        .children(
            join.error
                .as_ref()
                .map(|error| text(error.as_str()).font(SMALL).color(p.danger_text)),
        )
        .child(
            row()
                .key("join-footer")
                .w_full()
                .pt(12.0)
                .gap(8.0)
                .center_y()
                .child(
                    text_button("join-create", "Create your own server", p)
                        .on_press(|s: &mut State| s.new_server()),
                )
                .child(el().grow(1.0))
                .child(
                    button("join-cancel", "Cancel", Tone::Secondary, p)
                        .on_press(|s: &mut State| s.close_join()),
                )
                .child(
                    button("join-submit", "Join server", Tone::Primary, p)
                        .preserve_focus_on_press(true)
                        .on_press(|s: &mut State| s.submit_join()),
                ),
        );
    dialog(
        "join-dialog",
        "Join a server",
        p,
        |s: &mut State| s.close_join(),
        card,
    )
}
