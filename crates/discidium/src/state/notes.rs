use discidium_core::model::UserId;

use super::*;

pub const LONGEST_NOTE: usize = 256;

pub struct NoteEdit {
    pub user: UserId,
    pub text: TextEdit,
    loaded: bool,
}

impl ClientScreen {
    pub(super) fn open_note(&mut self, user: UserId) {
        self.close_note();
        let cache = self.session.cache();
        let own = cache.me().is_none_or(|me| me.bot || me.id == user);
        let known = cache.note(user).map(str::to_owned);
        drop(cache);
        if own {
            return;
        }
        self.note = Some(NoteEdit {
            user,
            loaded: known.is_some(),
            text: TextEdit::new(known.unwrap_or_default()),
        });
        self.session.load_note(user);
    }

    pub(super) fn fill_note(&mut self) {
        let Some(note) = self.note.as_mut().filter(|note| !note.loaded) else {
            return;
        };
        if let Some(known) = self.session.cache().note(note.user) {
            note.loaded = true;
            if note.text.text.is_empty() {
                let focused = note.text.focused;
                note.text = TextEdit::new(known);
                note.text.focused = focused;
            }
        }
    }

    pub(super) fn close_note(&mut self) {
        let Some(note) = self.note.take() else {
            return;
        };
        let written: String = note.text.text.trim().chars().take(LONGEST_NOTE).collect();
        if note.loaded || !written.is_empty() {
            self.session.save_note(note.user, written);
        }
    }
}

impl State {
    pub fn note_field(&mut self) -> &mut TextEdit {
        match &mut self.screen {
            Screen::Client(client) => match &mut client.note {
                Some(note) => &mut note.text,
                None => &mut self.scratch,
            },
            Screen::Starting | Screen::Login(_) => &mut self.scratch,
        }
    }
}
