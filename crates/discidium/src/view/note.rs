use rune::{El, col, text, text_input};

use super::controls::section;
use crate::palette::{Palette, SMALL};
use crate::state::{ClientScreen, State};

pub(in crate::view) fn block(client: &ClientScreen, p: &Palette) -> Option<El> {
    let note = client.note.as_ref()?;
    let body = if client.online() {
        text_input(&note.text, SMALL)
            .key("note-field")
            .label("Note")
            .placeholder("Only you can see this", p.faint)
            .color(p.text)
            .w_full()
            .min_h(34.0)
            .padding(8.0)
            .radius(6.0)
            .fill(p.input)
            .on_edit(|s: &mut State| s.note_field())
    } else {
        if note.text.text.is_empty() {
            return None;
        }
        text(note.text.text.clone())
            .font(SMALL)
            .color(p.text)
            .wrap_anywhere()
    };
    Some(
        col()
            .key("profile-note")
            .w_full()
            .gap(4.0)
            .child(section("Note", p))
            .child(body),
    )
}
