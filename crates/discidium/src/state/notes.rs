use discidium_core::model::UserId;

use super::*;

pub const LONGEST_NOTE: usize = 256;

pub struct NoteEdit {
    pub user: UserId,
    pub text: TextEdit,
    original: String,
}

impl ClientScreen {
    pub(super) fn open_note(&mut self, user: UserId) {
        self.close_note();
        let cache = self.session.cache();
        if cache.me().is_none_or(|me| me.bot || me.id == user) {
            return;
        }
        let original = cache.note(user).unwrap_or_default().to_owned();
        drop(cache);
        self.note = Some(NoteEdit {
            user,
            text: TextEdit::new(original.clone()),
            original,
        });
        if self.online() {
            self.session.load_note(user);
        }
    }

    pub(super) fn fill_note(&mut self) {
        let Some(note) = &mut self.note else {
            return;
        };
        let known = self
            .session
            .cache()
            .note(note.user)
            .unwrap_or_default()
            .to_owned();
        if note.text.text == note.original && known != note.original {
            let focused = note.text.focused;
            note.text = TextEdit::new(known.clone());
            note.text.focused = focused;
        }
        note.original = known;
    }

    pub(super) fn close_note(&mut self) {
        let Some(note) = self.note.take() else {
            return;
        };
        if self.online() && note.text.text != note.original {
            let written = note.text.text.trim().chars().take(LONGEST_NOTE).collect();
            self.session.save_note(note.user, written);
        }
    }
}

impl State {
    pub fn note_field(&mut self) -> &mut TextEdit {
        if let Screen::Client(client) = &mut self.screen
            && client.online()
            && let Some(note) = &mut client.note
        {
            return &mut note.text;
        }
        &mut self.scratch
    }
}
