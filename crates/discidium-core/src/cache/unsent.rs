use std::path::PathBuf;
use std::sync::Arc;

use discidium_model::{Attachment, Id};
use serde::{Deserialize, Serialize};

use super::*;
use crate::ReplyTo;

#[derive(Clone, PartialEq, Eq)]
pub enum FileSource {
    Disk(PathBuf),
    Memory { id: u64, bytes: Arc<[u8]> },
}

impl FileSource {
    pub fn memory(bytes: Vec<u8>) -> Self {
        Self::Memory {
            id: fastrand::u64(..),
            bytes: bytes.into(),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct OutgoingFile {
    pub name: String,
    pub size: Option<u64>,
    pub source: FileSource,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VoiceClip {
    pub seconds: f64,
    pub waveform: Vec<u8>,
}

#[derive(Clone, PartialEq)]
pub struct Outgoing {
    pub channel: ChannelId,
    pub content: String,
    pub stickers: Vec<StickerItem>,
    pub files: Vec<OutgoingFile>,
    pub voice: Option<VoiceClip>,
    pub reply_to: Option<ReplyTo>,
}

impl Outgoing {
    pub const fn new(channel: ChannelId, content: String) -> Self {
        Self {
            channel,
            content,
            stickers: Vec::new(),
            files: Vec::new(),
            voice: None,
            reply_to: None,
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct Unsent {
    pub message: Outgoing,
    pub error: Option<String>,
}

impl Unsent {
    const fn is_uploading(&self) -> bool {
        self.error.is_none() && !self.message.files.is_empty()
    }

    fn draw(&self, id: MessageId, guild_id: Option<GuildId>, author: User) -> Message {
        let files = self.message.files.iter().zip(0..);
        Message {
            id,
            channel_id: self.message.channel,
            guild_id,
            author,
            content: self.message.content.clone(),
            timestamp: String::new(),
            edited_timestamp: None,
            attachments: files
                .map(|(file, index)| Attachment {
                    id: Id::new(index),
                    filename: file.name.clone(),
                    url: String::new(),
                    proxy_url: None,
                    content_type: None,
                    size: file.size.unwrap_or_default(),
                    width: None,
                    height: None,
                    duration_secs: None,
                    waveform: None,
                })
                .collect(),
            embeds: Vec::new(),
            mentions: Vec::new(),
            mention_everyone: false,
            kind: 0,
            nonce: Some(serde_json::Value::String(id.to_string())),
            referenced_message: None,
            flags: 0,
            reactions: Vec::new(),
            sticker_items: self.message.stickers.clone(),
            mention_roles: Vec::new(),
            member: None,
            pinned: false,
            message_snapshots: Vec::new(),
            poll: None,
            components: Vec::new(),
            application_id: None,
            interaction: None,
            thread: None,
            actor: None,
            call: None,
        }
    }
}

impl Cache {
    pub fn unsent(&self) -> impl Iterator<Item = (MessageId, &Unsent)> {
        self.unsent.iter().map(|(nonce, unsent)| (*nonce, unsent))
    }

    pub fn keep_unsent(&mut self, nonce: MessageId, unsent: Unsent) {
        self.version = self.version.wrapping_add(1);
        self.unsent.insert(nonce, unsent);
        self.show_unsent(nonce);
    }

    pub fn take_unsent(&mut self, nonce: MessageId) -> Option<Unsent> {
        let unsent = self.unsent.remove(&nonce)?;
        self.remove_message(unsent.message.channel, nonce);
        Some(unsent)
    }

    pub fn fail_unsent(&mut self, nonce: MessageId, error: String) {
        if let Some(unsent) = self.unsent.get_mut(&nonce) {
            unsent.error = Some(error);
            self.version = self.version.wrapping_add(1);
            self.show_unsent(nonce);
        }
    }

    fn show_unsent(&mut self, nonce: MessageId) {
        let Some(unsent) = self.unsent.get(&nonce).filter(|one| !one.is_uploading()) else {
            return;
        };
        let Some(me) = self.me.clone() else {
            return;
        };
        let channel = unsent.message.channel;
        let guild = self.channels.get(&channel).and_then(|c| c.guild_id);
        let messages = self.messages.entry(channel).or_default();
        if messages.detached {
            return;
        }
        let state = unsent
            .error
            .clone()
            .map_or(MessageState::Pending, MessageState::Failed);
        messages.upsert(unsent.draw(nonce, guild, me), state);
    }

    pub(super) fn show_all_unsent(&mut self, only: Option<ChannelId>) {
        let nonces: Vec<MessageId> = self
            .unsent()
            .filter(|(_, unsent)| only.is_none_or(|only| unsent.message.channel == only))
            .map(|(nonce, _)| nonce)
            .collect();
        for nonce in nonces {
            self.show_unsent(nonce);
        }
    }

    pub(super) fn forget_unsent_in(&mut self, channel: ChannelId) {
        self.unsent
            .retain(|_, unsent| unsent.message.channel != channel);
    }
}

#[cfg(test)]
mod tests;
