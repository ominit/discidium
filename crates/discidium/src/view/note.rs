use rune::{El, col, text_input};

use super::controls::section;
use crate::palette::{Palette, SMALL};
use crate::state::State;
use crate::state::notes::NoteEdit;

pub(in crate::view) fn block(note: &NoteEdit, p: &Palette) -> El {
    col()
        .key("profile-note")
        .w_full()
        .gap(4.0)
        .child(section("Note", p))
        .child(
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
                .on_edit(|s: &mut State| s.note_field()),
        )
}
