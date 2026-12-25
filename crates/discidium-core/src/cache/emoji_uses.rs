use discidium_model::{EmojiUse, EmojiUses, UsedIn};
use serde::{Deserialize, Serialize};

use super::Cache;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeptEmojiUses {
    uses: EmojiUses,
    unsaved: Vec<EmojiUse>,
}

#[derive(Debug, Default)]
pub(super) struct Counter {
    asked: bool,
    restored: bool,
    saved: Option<EmojiUses>,
    version: Option<u32>,
    unsaved: Vec<EmojiUse>,
    uses: EmojiUses,
}

pub(crate) struct UnsavedUses {
    pub count: usize,
    pub settings: String,
    pub based_on: Option<u32>,
}

impl Counter {
    pub(super) fn after_reconnect(self, bot: bool) -> Self {
        if bot {
            return self;
        }
        let mut counter = Self {
            restored: self.restored,
            unsaved: self.unsaved,
            ..Self::default()
        };
        counter.recount();
        counter
    }

    fn recount(&mut self) {
        self.uses = self.saved.clone().unwrap_or_default();
        for used in &self.unsaved {
            self.uses.track(used);
        }
    }
}

impl Cache {
    fn counts_emoji_here(&self) -> bool {
        self.me.as_ref().is_some_and(|me| me.bot)
    }

    pub fn frequent_emoji(&self, used_in: UsedIn, now_ms: u64) -> Vec<&str> {
        self.emoji_uses.uses.frequent(used_in, now_ms)
    }

    pub(crate) const fn emoji_uses_loaded(&self) -> bool {
        self.emoji_uses.saved.is_some()
    }

    pub(crate) const fn ask_emoji_uses(&mut self) -> bool {
        !std::mem::replace(&mut self.emoji_uses.asked, true)
    }

    pub(crate) fn note_emoji(&mut self, uses: Vec<EmojiUse>) {
        self.version = self.version.wrapping_add(1);
        for used in &uses {
            self.emoji_uses.uses.track(used);
        }
        if !self.counts_emoji_here() {
            self.emoji_uses.unsaved.extend(uses);
        }
    }

    pub(crate) fn set_emoji_uses(&mut self, encoded: &str, partial: bool) -> bool {
        let counter = &mut self.emoji_uses;
        let known = counter.saved.take().unwrap_or_default();
        let read = known.read(encoded, partial);
        let readable = read.is_some();
        let (saved, version) = read.unwrap_or((known, None));
        counter.saved = Some(saved);
        counter.version = version.or(counter.version);
        counter.recount();
        self.version = self.version.wrapping_add(1);
        readable
    }

    pub(crate) fn unsaved_emoji_uses(&self, now_ms: u64) -> Option<UnsavedUses> {
        let counter = &self.emoji_uses;
        if counter.saved.is_none() || counter.unsaved.is_empty() {
            return None;
        }
        Some(UnsavedUses {
            count: counter.unsaved.len(),
            settings: counter.uses.to_proto(&counter.unsaved, now_ms),
            based_on: counter.version,
        })
    }

    pub(crate) fn oldest_unsaved_emoji_use(&self) -> Option<u64> {
        let unsaved = self.emoji_uses.unsaved.iter();
        unsaved.map(|used| used.at_ms).min()
    }

    pub(crate) fn emoji_uses_saved(&mut self, count: usize) {
        let unsaved = &mut self.emoji_uses.unsaved;
        unsaved.drain(..count.min(unsaved.len()));
    }

    pub fn kept_emoji_uses(&self) -> KeptEmojiUses {
        KeptEmojiUses {
            uses: if self.counts_emoji_here() {
                self.emoji_uses.uses.clone()
            } else {
                EmojiUses::default()
            },
            unsaved: self.emoji_uses.unsaved.clone(),
        }
    }

    pub(crate) fn restore_emoji_uses(&mut self, kept: KeptEmojiUses) {
        if std::mem::replace(&mut self.emoji_uses.restored, true) {
            return;
        }
        self.version = self.version.wrapping_add(1);
        if self.counts_emoji_here() {
            self.emoji_uses.uses = kept.uses;
        } else {
            self.emoji_uses.unsaved = kept.unsaved;
            self.emoji_uses.recount();
        }
    }
}
