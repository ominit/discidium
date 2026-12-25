use discidium_model::UserId;

use super::Cache;

impl Cache {
    pub fn note(&self, user: UserId) -> Option<&str> {
        self.notes.get(&user)?.as_deref()
    }

    pub(crate) fn ask_note(&mut self, user: UserId) -> bool {
        if self.notes.contains_key(&user) {
            return false;
        }
        self.notes.insert(user, None);
        true
    }

    pub(crate) fn set_note(&mut self, user: UserId, note: String) {
        self.version = self.version.wrapping_add(1);
        self.notes.insert(user, Some(note));
    }

    pub(crate) fn forget_note(&mut self, user: UserId) {
        self.notes.remove(&user);
    }
}
