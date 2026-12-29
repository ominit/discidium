use std::path::Path;

use discidium_core::PostDraft;
use discidium_core::model::{ChannelId, ForumTag, Id};
use rune::TextEdit;

use super::files::{StagedFile, outgoing};
use super::password_login::focused;
use super::servers::{Dialog, Manage, written};
use super::{ClientScreen, State};
use crate::unsent::{SavedPost, SavedText};

pub const MOST_TAGS: usize = 5;
const LONGEST_TITLE: usize = 100;
const REQUIRE_TAG: u64 = 1 << 4;

pub struct PostDialog {
    pub forum: ChannelId,
    pub title: TextEdit,
    pub body: TextEdit,
    pub tags: Vec<Id<ForumTag>>,
    pub files: Vec<StagedFile>,
}

impl PostDialog {
    fn new(forum: ChannelId) -> Self {
        Self {
            forum,
            title: focused(TextEdit::new("")),
            body: TextEdit::new(""),
            tags: Vec::new(),
            files: Vec::new(),
        }
    }

    pub(super) fn is_written(&self) -> bool {
        written(&self.title).is_some() || written(&self.body).is_some() || !self.files.is_empty()
    }

    pub(super) fn save(&self, folder: &Path) -> SavedPost {
        SavedPost {
            title: SavedText::of(&self.title),
            body: SavedText::of(&self.body),
            tags: self.tags.clone(),
            files: self.files.iter().map(|file| file.save(folder)).collect(),
        }
    }

    pub(super) fn restore(forum: ChannelId, saved: SavedPost, files: Vec<StagedFile>) -> Self {
        Self {
            forum,
            title: focused(saved.title.open()),
            body: saved.body.open(),
            tags: saved.tags,
            files,
        }
    }
}

impl Manage {
    pub(super) fn posts(&self) -> impl Iterator<Item = &PostDialog> {
        let kept = self.unposted.values().map(Box::as_ref);
        kept.chain(self.post())
    }

    pub(super) fn post(&self) -> Option<&PostDialog> {
        if let Some(Dialog::Post(dialog)) = &self.dialog {
            Some(dialog)
        } else {
            None
        }
    }
}

impl ClientScreen {
    pub(super) fn staged_mut(&mut self) -> impl Iterator<Item = &mut StagedFile> {
        let posted = if let Some(Dialog::Post(post)) = &mut self.manage.dialog {
            Some(&mut post.files)
        } else {
            None
        };
        self.files.iter_mut().chain(posted.into_iter().flatten())
    }

    fn post_problem(&self, post: &PostDialog, content: &str) -> Option<String> {
        let cache = self.session.cache();
        let channel = cache.channel(post.forum)?;
        let Some(title) = written(&post.title) else {
            return Some("Give your post a title first.".to_owned());
        };
        if title.chars().count() > LONGEST_TITLE {
            return Some(format!(
                "The title can be {LONGEST_TITLE} characters at most."
            ));
        }
        if content.is_empty() && post.files.is_empty() {
            return Some("Write something or attach a file first.".to_owned());
        }
        let needs_tag = channel.flags & REQUIRE_TAG != 0 && !cache.usable_tags(channel).is_empty();
        drop(cache);
        if needs_tag && post.tags.is_empty() {
            return Some("This forum needs at least one tag on every post.".to_owned());
        }
        let excess = content.chars().count().saturating_sub(self.message_limit());
        (excess > 0).then(|| format!("Your message is {excess} characters too long."))
    }
}

impl State {
    pub fn new_post(&mut self, forum: ChannelId) {
        if let Some(client) = self.client_mut() {
            let post = client
                .manage
                .unposted
                .remove(&forum)
                .unwrap_or_else(|| Box::new(PostDialog::new(forum)));
            client.manage.open(Dialog::Post(post));
        }
    }

    pub fn toggle_tag(&mut self, tag: Id<ForumTag>) {
        let Some(post) = self
            .client_mut()
            .and_then(|client| client.manage.post_mut())
        else {
            return;
        };
        if post.tags.contains(&tag) {
            post.tags.retain(|known| *known != tag);
        } else if post.tags.len() < MOST_TAGS {
            post.tags.push(tag);
        }
    }

    pub fn submit_post(&mut self) {
        if !self.can_submit() {
            return;
        }
        let Some(client) = self.client() else {
            return;
        };
        let Some(post) = client.manage.post() else {
            return;
        };
        let here = client.guild_here(&client.session.cache());
        let content = self.written(&post.body, here);
        let problem = client.post_problem(post, &content);
        let Some(client) = self.client_mut() else {
            return;
        };
        if client.manage.busy.is_some() {
            return;
        }
        if problem.is_some() {
            client.manage.error = problem;
            return;
        }
        let session = client.session.clone();
        let Some(post) = client.manage.post_mut() else {
            return;
        };
        let draft = PostDraft {
            title: written(&post.title).unwrap_or_default(),
            tags: post.tags.clone(),
            content,
            files: outgoing(&post.files),
        };
        let id = session.create_post(post.forum, draft);
        client.manage.error = None;
        client.manage.busy = Some(id);
    }
}
