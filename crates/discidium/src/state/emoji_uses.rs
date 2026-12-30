use std::collections::BTreeMap;

use discidium_core::KeptEmojiUses;
use discidium_core::model::UserId;

use super::*;

pub(super) struct Saved {
    file: Option<PathBuf>,
    known: BTreeMap<UserId, KeptEmojiUses>,
}

impl Saved {
    pub fn load(file: Option<PathBuf>) -> Self {
        let known = file
            .as_ref()
            .and_then(|file| std::fs::read(file).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self { file, known }
    }

    fn keep(&mut self, account: UserId, uses: KeptEmojiUses) {
        if self.known.get(&account) == Some(&uses) {
            return;
        }
        self.known.insert(account, uses);
        let Some(file) = &self.file else {
            return;
        };
        let written = serde_json::to_string(&self.known)
            .map_err(std::io::Error::other)
            .and_then(|text| crate::private_file::write(file, &text));
        if let Err(error) = written {
            warn!(%error, "could not save the emoji you use");
        }
    }
}

impl State {
    pub(super) fn remember_emoji_uses(&mut self, session: SessionId, event: &ClientEvent) {
        let connected = matches!(event, ClientEvent::Connection(ConnectionState::Connected));
        if !connected && !matches!(event, ClientEvent::EmojiUsesChanged) {
            return;
        }
        let Some(session) = self
            .everyone()
            .map(|client| &client.session)
            .find(|known| known.id() == session)
            .cloned()
        else {
            return;
        };
        let Some(account) = session.cache().me().map(|me| me.id) else {
            return;
        };
        if connected {
            if let Some(kept) = self.stores.emoji_uses.borrow().known.get(&account).cloned() {
                session.restore_emoji_uses(kept);
            }
            return;
        }
        let kept = session.cache().kept_emoji_uses();
        self.stores.emoji_uses.borrow_mut().keep(account, kept);
    }
}
