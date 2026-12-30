use std::path::Path;

use discidium_core::Outgoing;
use discidium_core::model::UserId;

use super::files::StagedFile;
use super::polls::PollDraft;
use super::posts::PostDialog;
use super::recording::VoiceNote;
use super::*;
use crate::unsent::{Kept, SavedAttachment, SavedBox, SavedFile, SavedMessage, SavedText};

const PAUSE: Duration = Duration::from_secs(1);
const INTERRUPTED: &str = "interrupted while sending, so it may have arrived";

#[derive(Default)]
pub(super) struct Unsent {
    pub text: TextEdit,
    pub files: Vec<StagedFile>,
    pub draft: Draft,
}

#[derive(Default)]
pub(super) struct Keeping {
    pub account: Option<UserId>,
    asked: bool,
    pub seen: Option<Saved>,
    due: Option<Instant>,
}

impl Unsent {
    pub fn is_empty(&self) -> bool {
        self.text.text.trim().is_empty() && self.files.is_empty() && self.draft == Draft::Message
    }

    fn save(text: &TextEdit, files: &[StagedFile], draft: &Draft, folder: &Path) -> SavedBox {
        SavedBox {
            text: SavedText::of(text),
            files: files.iter().map(|file| file.save(folder)).collect(),
            draft: draft.clone(),
        }
    }

    fn put_before(&mut self, saved: SavedBox, files: Vec<StagedFile>) {
        saved.text.put_before(&mut self.text);
        self.files.splice(..0, files);
        if self.draft == Draft::Message {
            self.draft = saved.draft;
        }
    }
}

impl Keeping {
    pub fn set_aside(self) -> Self {
        Self {
            asked: false,
            ..self
        }
    }
}

pub(super) fn interrupted(unsent: discidium_core::Unsent) -> discidium_core::Unsent {
    discidium_core::Unsent {
        error: unsent.error.or_else(|| Some(INTERRUPTED.to_owned())),
        ..unsent
    }
}

impl ClientScreen {
    pub(super) fn put_down(&mut self) -> Unsent {
        Unsent {
            text: std::mem::take(&mut self.composer),
            files: std::mem::take(&mut self.files),
            draft: std::mem::take(&mut self.draft),
        }
    }

    pub(super) fn take_up(&mut self, unsent: Unsent) {
        self.composer = unsent.text;
        self.files = unsent.files;
        self.draft = unsent.draft;
        let end = self.composer.text.len();
        self.composer.set_caret(end);
        self.last_draft.clone_from(&self.composer.text);
    }

    fn saved(&self, folder: &Path) -> Saved {
        let mut boxes: std::collections::BTreeMap<ChannelId, SavedBox> = self
            .drafts
            .iter()
            .map(|(channel, unsent)| {
                let saved = Unsent::save(&unsent.text, &unsent.files, &unsent.draft, folder);
                (*channel, saved)
            })
            .collect();
        if let Some(channel) = self.channel {
            let open = Unsent::save(&self.composer, &self.files, &self.draft, folder);
            boxes.insert(channel, open);
        }
        boxes.retain(|_, unsent| unsent.is_written());
        let posts = self.manage.posts();
        let posts = posts.map(|post| (post.forum, post.save(folder)));
        let polls = self.polls.values().chain(&self.poll);
        let polls = polls.map(|poll| (poll.channel, poll.save()));
        let polls = polls.filter(|(_, poll)| poll.is_written()).collect();
        let cache = self.session.cache();
        let messages = cache.unsent().map(|(nonce, unsent)| {
            let message = &unsent.message;
            let files = message.files.iter();
            let saved = SavedMessage {
                channel: message.channel,
                content: message.content.clone(),
                stickers: message.stickers.clone(),
                files: files.map(|file| SavedFile::of(file, folder)).collect(),
                voice: message.voice.clone(),
                reply_to: message.reply_to,
                error: unsent.error.clone(),
            };
            (nonce, saved)
        });
        let messages = messages.collect();
        drop(cache);
        Saved {
            boxes,
            posts: posts.filter(|(_, post)| post.is_written()).collect(),
            polls,
            messages,
            recording: self.voice_note.as_ref().and_then(|note| note.save(folder)),
        }
    }

    fn kept_files(&self) -> Vec<Kept> {
        let waiting = self.drafts.values().flat_map(|unsent| &unsent.files);
        let posts = self.manage.posts().flat_map(|post| &post.files);
        let staged = self.files.iter().chain(waiting).chain(posts);
        let staged = staged.map(|file| &file.source);
        let recorded = self.voice_note.iter().filter_map(VoiceNote::source);
        let cache = self.session.cache();
        let sent = cache.unsent().flat_map(|(_, unsent)| &unsent.message.files);
        let sent = sent.map(|file| &file.source);
        let kept = staged.chain(recorded).chain(sent).filter_map(Kept::of);
        let kept = kept.collect();
        drop(cache);
        kept
    }

    fn give_back(&mut self, saved: Saved, folder: &Path, mut ids: std::ops::RangeFrom<u64>) {
        self.keeping.seen = Some(saved.clone());
        let mut open = |files: Vec<SavedAttachment>| -> Vec<StagedFile> {
            let files = files.into_iter().zip(&mut ids);
            files
                .map(|(file, id)| StagedFile::restore(file, id, folder))
                .collect()
        };
        for (channel, mut unsent) in saved.boxes {
            let files = open(std::mem::take(&mut unsent.files));
            if self.channel == Some(channel) {
                let focused = self.composer.focused;
                let mut open = self.put_down();
                open.put_before(unsent, files);
                self.take_up(open);
                self.composer.focused = focused;
            } else {
                let waiting = self.drafts.entry(channel).or_default();
                waiting.put_before(unsent, files);
            }
        }
        for (forum, mut post) in saved.posts {
            let files = open(std::mem::take(&mut post.files));
            let post = PostDialog::restore(forum, post, files);
            self.manage.unposted.entry(forum).or_insert(Box::new(post));
        }
        for (channel, poll) in saved.polls {
            let poll = PollDraft::restore(channel, poll);
            self.polls.entry(channel).or_insert(poll);
        }
        let messages = saved.messages.into_iter().map(|(nonce, saved)| {
            let files = saved.files.into_iter();
            let message = Outgoing {
                channel: saved.channel,
                content: saved.content,
                stickers: saved.stickers,
                files: files.map(|file| file.open(folder)).collect(),
                voice: saved.voice,
                reply_to: saved.reply_to,
            };
            let error = saved.error;
            (
                nonce,
                interrupted(discidium_core::Unsent { message, error }),
            )
        });
        self.session.restore_unsent(messages);
        if self.voice_note.is_none() {
            self.voice_note = saved.recording.map(|note| VoiceNote::restore(note, folder));
        }
        self.refresh();
    }

    fn notice_unsent(&mut self, store: &UnsentStore, now: Instant) {
        let (Some(account), Some(seen)) = (self.keeping.account, &self.keeping.seen) else {
            return;
        };
        let saved = self.saved(&store.folder(account));
        if *seen != saved {
            self.keeping.seen = Some(saved);
            self.keeping.due = Some(now + PAUSE);
        }
    }

    fn save_noticed(&mut self, store: &UnsentStore) {
        if self.keeping.due.take().is_some()
            && let (Some(account), Some(seen)) = (self.keeping.account, &self.keeping.seen)
        {
            store.save(account, seen.clone(), self.kept_files());
        }
    }
}

impl State {
    pub(super) fn everyone_mut(&mut self) -> impl Iterator<Item = &mut ClientScreen> {
        let current = match &mut self.screen {
            Screen::Client(client) => Some(client.as_mut()),
            Screen::Starting | Screen::Login(_) => None,
        };
        current.into_iter().chain(self.behind.as_deref_mut())
    }

    pub(super) fn load_unsent(&mut self, session: SessionId) {
        let (inbox, wake) = (self.inbox_tx.clone(), Arc::clone(&self.backend.wake));
        let store = self.stores.unsent.clone();
        let Some(client) = self
            .everyone_mut()
            .find(|client| client.session.id() == session)
        else {
            return;
        };
        client.keeping.account = client.session.cache().me().map(|me| me.id);
        let (Some(store), Some(account)) = (store, client.keeping.account) else {
            return;
        };
        if client.keeping.seen.is_some() || std::mem::replace(&mut client.keeping.asked, true) {
            return;
        }
        store.load(
            account,
            Box::new(move |saved| {
                if inbox.send(Inbox::Unsent { session, saved }).is_ok() {
                    wake();
                }
            }),
        );
    }

    pub(super) fn unsent_loaded(&mut self, session: SessionId, saved: Saved) {
        let Some(store) = self.stores.unsent.clone() else {
            return;
        };
        let count = u64::try_from(saved.staged().count()).unwrap_or_default();
        let first = self.stores.reserve_files(count);
        let client = self
            .everyone_mut()
            .find(|client| client.session.id() == session);
        if let Some(client) = client
            && let Some(account) = client.keeping.account
        {
            client.give_back(saved, &store.folder(account), first..);
        }
    }

    pub(super) fn keep_unsent(&mut self, tx: &mut Tx) {
        let Some(store) = self.stores.unsent.clone() else {
            return;
        };
        let now = Instant::now();
        for client in self.everyone_mut() {
            client.notice_unsent(&store, now);
            let Some(due) = client.keeping.due else {
                continue;
            };
            if due <= now {
                client.save_noticed(&store);
            } else {
                tx.wake_after(due.saturating_duration_since(now));
            }
        }
    }

    pub(super) fn save_unsent(&mut self) {
        self.finish_recording();
        let Some(store) = self.stores.unsent.clone() else {
            return;
        };
        let now = Instant::now();
        for client in self.everyone_mut() {
            client.notice_unsent(&store, now);
            client.save_noticed(&store);
        }
    }

    pub(super) fn forget_unsent(&self, account: UserId) {
        if let Some(store) = &self.stores.unsent {
            store.forget(account);
        }
    }
}
