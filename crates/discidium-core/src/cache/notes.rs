use super::reconnect::Fetch;
use super::*;

impl Cache {
    pub fn note(&self, user: UserId) -> Option<&str> {
        self.notes.get(&user).map(String::as_str)
    }

    pub(crate) fn ask_note(&mut self, user: UserId, asked: Instant) -> bool {
        if self.asked_notes.contains_key(&user) {
            return false;
        }
        self.asked_notes.insert(user, Fetch::Loading(asked));
        true
    }

    pub(crate) fn set_note(&mut self, user: UserId, note: String) {
        self.version = self.version.wrapping_add(1);
        self.asked_notes.insert(user, Fetch::Current);
        self.notes.insert(user, note);
    }

    pub(crate) fn finish_note(&mut self, user: UserId, asked: Instant, note: Option<String>) {
        if self.asked_notes.get(&user) != Some(&Fetch::Loading(asked)) {
            return;
        }
        if let Some(note) = note {
            self.set_note(user, note);
        } else {
            self.asked_notes.remove(&user);
        }
    }
}
