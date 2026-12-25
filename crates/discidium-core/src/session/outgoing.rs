use std::sync::{Arc, PoisonError};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use discidium_http::{CreateMessage, Endpoint, MessageReference, Upload, UploadedFile};
use discidium_model::{ChannelId, Message, MessageId, VOICE_MESSAGE};
use futures_util::future::try_join_all;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::task::AbortHandle;
use tokio::time::{Instant, sleep};
use tracing::debug;

use super::{AccountKind, ClientEvent, Error, ReplyTo, Session, Shared, now_ms};

const DISCORD_EPOCH_MS: u64 = 1_420_070_400_000;
const DAY_MS: u64 = 24 * 60 * 60 * 1000;
const TYPING_REPEAT: Duration = Duration::from_secs(8);
const TYPING_DELAY: Duration = Duration::from_millis(1500);
const FORWARD: u8 = 1;
const TYPING_CROWD: usize = 5;
const VOICE_FILE: &str = "voice-message.ogg";

pub struct Typing {
    channel: ChannelId,
    started: Instant,
    waiting: Option<AbortHandle>,
}

#[derive(Deserialize)]
struct UploadTargets {
    attachments: Vec<UploadTarget>,
}

#[derive(Deserialize)]
struct UploadTarget {
    upload_url: String,
    upload_filename: String,
}

#[derive(Deserialize)]
struct Pins {
    items: Vec<Pin>,
}

#[derive(Deserialize)]
struct Pin {
    message: Value,
}

#[derive(Default)]
pub(super) struct Reply {
    pub reference: Option<MessageReference>,
    pub allowed_mentions: Option<Value>,
}

#[derive(Clone, PartialEq)]
pub struct VoiceMessage {
    pub ogg: Vec<u8>,
    pub seconds: f64,
    pub waveform: Vec<u8>,
}

#[derive(Clone, PartialEq, Eq)]
pub enum OutgoingFile {
    Path {
        path: std::path::PathBuf,
        name: String,
    },
    Ready(Upload),
}

impl Session {
    pub(super) fn reply(&self, channel: ChannelId, reply_to: Option<ReplyTo>) -> Reply {
        let Some(reply) = reply_to else {
            return Reply::default();
        };
        Reply {
            reference: Some(MessageReference {
                kind: None,
                guild_id: self
                    .cache()
                    .channel(channel)
                    .and_then(|channel| channel.guild_id),
                message_id: reply.message,
                channel_id: channel,
            }),
            allowed_mentions: (!reply.ping).then(|| {
                json!({
                    "parse": ["users", "roles", "everyone"],
                    "replied_user": false,
                })
            }),
        }
    }

    pub fn send_files(
        &self,
        channel: ChannelId,
        content: String,
        outgoing: Vec<OutgoingFile>,
        reply_to: Option<ReplyTo>,
    ) {
        self.stop_typing(channel);
        let reply = self.reply(channel, reply_to);
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            match read_files(outgoing).await {
                Ok(files) => upload(&shared, channel, content, files, reply, None).await,
                Err((name, error)) => {
                    shared.publish(&ClientEvent::RequestFailed {
                        action: format!("read {name}"),
                        error: error.to_string(),
                    });
                    shared.publish(&ClientEvent::UploadFinished { channel });
                }
            }
        });
    }

    pub fn send_uploads(
        &self,
        channel: ChannelId,
        content: String,
        files: Vec<Upload>,
        reply_to: Option<ReplyTo>,
    ) {
        self.stop_typing(channel);
        let reply = self.reply(channel, reply_to);
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            upload(&shared, channel, content, files, reply, None).await;
        });
    }

    pub fn send_voice_message(
        &self,
        channel: ChannelId,
        message: VoiceMessage,
        reply_to: Option<ReplyTo>,
    ) {
        let reply = self.reply(channel, reply_to);
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            let file = Upload {
                name: VOICE_FILE.to_owned(),
                bytes: message.ogg,
            };
            let voice = (message.seconds, STANDARD.encode(message.waveform));
            upload(
                &shared,
                channel,
                String::new(),
                vec![file],
                reply,
                Some(voice),
            )
            .await;
        });
    }

    pub fn start_typing(&self, channel: ChannelId) {
        let now = Instant::now();
        let mut typing = self
            .shared
            .typing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if typing
            .as_ref()
            .is_some_and(|typing| typing.channel != channel)
        {
            abandon(typing.take());
        }
        if typing.as_ref().is_some_and(|typing| {
            typing.waiting.is_some() || now.duration_since(typing.started) < TYPING_REPEAT
        }) {
            return;
        }
        let paused = typing
            .as_ref()
            .is_some_and(|typing| now.duration_since(typing.started) >= 2 * TYPING_REPEAT);
        let delay = if paused { Duration::ZERO } else { TYPING_DELAY };
        let shared = Arc::clone(&self.shared);
        let task = self.runtime.spawn(async move {
            sleep(delay).await;
            if let Some(typing) = shared
                .typing
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .as_mut()
            {
                typing.waiting = None;
            }
            let crowded = shared
                .cache
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .typing(channel, std::time::Instant::now())
                .len()
                >= TYPING_CROWD;
            if crowded {
                return;
            }
            if let Err(error) = shared.request(Endpoint::TriggerTyping { channel }).await {
                debug!(%error, "typing indicator not sent");
            }
        });
        *typing = Some(Typing {
            channel,
            started: now,
            waiting: Some(task.abort_handle()),
        });
    }

    pub fn stop_typing(&self, channel: ChannelId) {
        let mut typing = self
            .shared
            .typing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if typing
            .as_ref()
            .is_some_and(|typing| typing.channel == channel && typing.waiting.is_some())
        {
            abandon(typing.take());
        }
    }

    pub fn ack(&self, channel: ChannelId) {
        let (message, flags) = {
            let mut cache = self.shared.cache_mut();
            let Some(message) = cache.mark_read(channel) else {
                return;
            };
            (message, cache.changed_read_flags(channel))
        };
        if !self.capabilities().server_read_state {
            return;
        }
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            let token = shared
                .ack_token
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            let acked = shared
                .request(Endpoint::AckMessage {
                    channel,
                    message,
                    token,
                    last_viewed: days_since_epoch(now_ms()),
                    flags,
                })
                .await;
            match acked {
                Ok(response) => {
                    let next = serde_json::from_str::<Value>(&response.body)
                        .ok()
                        .and_then(|body| body.get("token").cloned())
                        .filter(|token| !token.is_null());
                    *shared
                        .ack_token
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner) = next;
                }
                Err(error) => debug!(%error, "read state not sent"),
            }
        });
    }

    pub fn forward(&self, source: ChannelId, message: MessageId, target: ChannelId) {
        let guild_id = self
            .cache()
            .channel(source)
            .and_then(|channel| channel.guild_id);
        let message = CreateMessage {
            mobile_network_type: self.shared.network_type(),
            content: String::new(),
            nonce: Some(MessageId::from_timestamp_ms(now_ms()).to_string()),
            tts: false,
            flags: 0,
            message_reference: Some(MessageReference {
                kind: Some(FORWARD),
                guild_id,
                message_id: message,
                channel_id: source,
            }),
            allowed_mentions: None,
            attachments: Vec::new(),
            sticker_ids: Vec::new(),
            poll: None,
        };
        self.background_request(
            Endpoint::CreateMessage {
                channel: target,
                message,
            },
            "forward the message",
        );
    }

    pub fn join_invite(&self, code: String) {
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            if let Err(error) = join(&shared, code).await {
                shared.publish(&ClientEvent::RequestFailed {
                    action: "join the server".to_owned(),
                    error: error.to_string(),
                });
            }
        });
    }

    pub fn set_pinned(&self, channel: ChannelId, message: MessageId, pinned: bool) {
        let (endpoint, action) = if pinned {
            (Endpoint::PinMessage { channel, message }, "pin the message")
        } else {
            (
                Endpoint::UnpinMessage { channel, message },
                "unpin the message",
            )
        };
        self.background_request(endpoint, action);
    }

    pub fn load_pins(&self, channel: ChannelId) {
        let first_load = self
            .shared
            .loading_pins
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(channel);
        if !first_load {
            return;
        }
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            match shared.request(Endpoint::GetPins { channel }).await {
                Ok(response) => {
                    let pins: Vec<Message> = serde_json::from_str::<Pins>(&response.body)
                        .map(|pins| pins.items)
                        .unwrap_or_default()
                        .into_iter()
                        .filter_map(|pin| serde_json::from_value(pin.message).ok())
                        .collect();
                    shared.cache_mut().set_pins(channel, pins);
                }
                Err(error) => {
                    shared.cache_mut().set_pins(channel, Vec::new());
                    shared.publish(&ClientEvent::RequestFailed {
                        action: "load the pinned messages".to_owned(),
                        error: error.to_string(),
                    });
                }
            }
            shared
                .loading_pins
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&channel);
            shared.publish(&ClientEvent::PinsLoaded { channel });
        });
    }
}

pub(super) async fn read_files(
    outgoing: Vec<OutgoingFile>,
) -> Result<Vec<Upload>, (String, std::io::Error)> {
    let mut files = Vec::with_capacity(outgoing.len());
    for file in outgoing {
        files.push(match file {
            OutgoingFile::Path { path, name } => match tokio::fs::read(&path).await {
                Ok(bytes) => Upload { name, bytes },
                Err(error) => return Err((name, error)),
            },
            OutgoingFile::Ready(upload) => upload,
        });
    }
    Ok(files)
}

fn abandon(typing: Option<Typing>) {
    if let Some(waiting) = typing.and_then(|typing| typing.waiting) {
        waiting.abort();
    }
}

fn days_since_epoch(now_ms: u64) -> u64 {
    now_ms.saturating_sub(DISCORD_EPOCH_MS).div_ceil(DAY_MS)
}

async fn join(shared: &Shared, code: String) -> Result<(), Error> {
    let invite: Value = shared
        .request(Endpoint::GetInvite { code: code.clone() })
        .await?
        .json()?;
    let session = shared
        .gateway_session
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let context = json!({
        "location": "Join Guild",
        "location_guild_id": invite.pointer("/guild/id"),
        "location_channel_id": invite.pointer("/channel/id"),
        "location_channel_type": invite.pointer("/channel/type"),
    });
    shared
        .request(Endpoint::JoinInvite {
            code,
            session,
            context,
        })
        .await?;
    Ok(())
}

async fn upload(
    shared: &Shared,
    channel: ChannelId,
    content: String,
    files: Vec<Upload>,
    reply: Reply,
    voice: Option<(f64, String)>,
) {
    let flags = if voice.is_some() { VOICE_MESSAGE } else { 0 };
    let describe = |mut attachments: Vec<UploadedFile>| {
        if let (Some((seconds, waveform)), Some(only)) = (&voice, attachments.first_mut()) {
            only.duration_secs = Some(*seconds);
            only.waveform = Some(waveform.clone());
        }
        attachments
    };
    let message = CreateMessage {
        mobile_network_type: shared.network_type(),
        content,
        nonce: Some(MessageId::from_timestamp_ms(now_ms()).to_string()),
        tts: false,
        flags,
        message_reference: reply.reference,
        allowed_mentions: reply.allowed_mentions,
        attachments: Vec::new(),
        sticker_ids: Vec::new(),
        poll: None,
    };
    let sent = match shared.kind {
        AccountKind::Bot => {
            let attachments = if voice.is_some() {
                describe(
                    files
                        .iter()
                        .map(|file| uploaded(0, file.name.clone(), String::new()))
                        .collect(),
                )
            } else {
                Vec::new()
            };
            let message = CreateMessage {
                attachments,
                ..message
            };
            shared
                .request(Endpoint::UploadMessage {
                    channel,
                    message: Box::new(message),
                    files,
                })
                .await
        }
        AccountKind::User => match store(shared, channel, files).await {
            Ok(attachments) => {
                let message = CreateMessage {
                    attachments: describe(attachments),
                    ..message
                };
                shared
                    .request(Endpoint::CreateMessage { channel, message })
                    .await
            }
            Err(error) => Err(error),
        },
    };
    match sent {
        Ok(response) => {
            if let Ok(message) = response.json::<Message>() {
                shared.cache_mut().confirm_sent(message);
            }
        }
        Err(error) => {
            shared.note_slow_mode(channel, &error);
            shared.publish(&ClientEvent::RequestFailed {
                action: "upload".to_owned(),
                error: error.to_string(),
            });
        }
    }
    shared.publish(&ClientEvent::UploadFinished { channel });
}

fn uploaded(index: usize, filename: String, uploaded_filename: String) -> UploadedFile {
    UploadedFile {
        id: index.to_string(),
        filename,
        uploaded_filename,
        duration_secs: None,
        waveform: None,
    }
}

pub(super) async fn store(
    shared: &Shared,
    channel: ChannelId,
    files: Vec<Upload>,
) -> Result<Vec<UploadedFile>, Error> {
    try_join_all(files.into_iter().enumerate().map(async |(index, file)| {
        if file.bytes.is_empty() {
            return Err(Error::EmptyFile(file.name));
        }
        let targets: UploadTargets = shared
            .request(Endpoint::CreateAttachment {
                channel,
                id: index,
                filename: file.name.clone(),
                size: file.bytes.len(),
            })
            .await?
            .json()?;
        let Some(target) = targets.attachments.into_iter().next() else {
            return Err(Error::NoUploadTarget);
        };
        shared.http.upload(&target.upload_url, file.bytes).await?;
        Ok(uploaded(index, file.name, target.upload_filename))
    }))
    .await
}

#[cfg(test)]
mod tests;
