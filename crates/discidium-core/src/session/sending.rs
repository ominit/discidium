use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use discidium_http::{MessageReference, Upload, UploadedFile};
use discidium_model::VOICE_MESSAGE;
use futures_util::future::try_join_all;
use serde_json::json;

use super::*;
use crate::{FileSource, Outgoing, OutgoingFile, Unsent, VoiceClip};

pub const VOICE_FILE: &str = "voice-message.ogg";

#[derive(Deserialize)]
struct UploadTargets {
    attachments: Vec<UploadTarget>,
}

#[derive(Deserialize)]
struct UploadTarget {
    upload_url: String,
    upload_filename: String,
}

impl Session {
    pub fn send(&self, message: Outgoing) -> MessageId {
        let (nonce, sending) = self.post(message);
        self.runtime.spawn(sending);
        nonce
    }

    pub fn send_message(
        &self,
        channel: ChannelId,
        content: String,
        reply_to: Option<ReplyTo>,
    ) -> MessageId {
        self.send(Outgoing {
            reply_to,
            ..Outgoing::new(channel, content)
        })
    }

    pub fn resend(&self, nonce: MessageId) -> Option<Outgoing> {
        let unsent = self.shared.cache_mut().take_unsent(nonce)?;
        self.send(unsent.message.clone());
        Some(unsent.message)
    }

    pub fn discard_unsent(&self, nonce: MessageId) {
        self.shared.cache_mut().take_unsent(nonce);
    }

    pub fn restore_unsent(&self, messages: impl IntoIterator<Item = (MessageId, Unsent)>) {
        let mut cache = self.shared.cache_mut();
        for (nonce, unsent) in messages {
            cache.keep_unsent(nonce, unsent);
        }
    }

    pub(super) fn post(
        &self,
        message: Outgoing,
    ) -> (
        MessageId,
        impl Future<Output = Result<(), String>> + Send + use<>,
    ) {
        let nonce = MessageId::from_timestamp_ms(now_ms());
        let channel = message.channel;
        let uploads = !message.files.is_empty();
        self.shared.cache_mut().keep_unsent(
            nonce,
            Unsent {
                message: message.clone(),
                error: None,
            },
        );
        self.stop_typing(channel);
        let shared = Arc::clone(&self.shared);
        let sending = async move {
            let sent = Box::pin(shared.deliver(nonce, message)).await;
            let result = match sent {
                Ok(message) => {
                    let id = message.id;
                    let mut cache = shared.cache_mut();
                    if cache.take_unsent(nonce).is_some() {
                        cache.confirm_sent(message);
                    }
                    drop(cache);
                    shared.publish(&ClientEvent::MessageSent { channel, nonce, id });
                    Ok(())
                }
                Err(error) => {
                    shared.note_slow_mode(channel, &error);
                    let error = error.to_string();
                    shared.cache_mut().fail_unsent(nonce, error.clone());
                    shared.publish(&ClientEvent::SendFailed {
                        channel,
                        nonce,
                        error: error.clone(),
                    });
                    if uploads {
                        shared.publish(&ClientEvent::RequestFailed {
                            action: "upload".to_owned(),
                            error: error.clone(),
                        });
                    }
                    Err(error)
                }
            };
            if uploads {
                shared.publish(&ClientEvent::UploadFinished { channel });
            }
            result
        };
        (nonce, sending)
    }
}

impl Shared {
    async fn deliver(&self, nonce: MessageId, message: Outgoing) -> Result<Message, Error> {
        let Outgoing {
            channel,
            content,
            stickers,
            files,
            voice,
            reply_to,
        } = message;
        let guild_id = self
            .cache()
            .channel(channel)
            .and_then(|channel| channel.guild_id);
        let files = read_files(files).await?;
        let (attachments, files) = match (self.kind, &voice) {
            (AccountKind::User, _) => (store(self, channel, files).await?, Vec::new()),
            (AccountKind::Bot, None) => (Vec::new(), files),
            (AccountKind::Bot, Some(_)) => {
                let names = files.iter().map(|file| file.name.clone());
                let described = names.map(|name| uploaded(0, name, String::new()));
                (described.collect(), files)
            }
        };
        let message = CreateMessage {
            mobile_network_type: self.network_type(),
            content,
            nonce: Some(nonce.to_string()),
            tts: false,
            flags: if voice.is_some() { VOICE_MESSAGE } else { 0 },
            message_reference: reply_to.map(|reply| MessageReference {
                kind: None,
                guild_id,
                message_id: reply.message,
                channel_id: channel,
            }),
            allowed_mentions: reply_to.filter(|reply| !reply.ping).map(|_| {
                json!({
                    "parse": ["users", "roles", "everyone"],
                    "replied_user": false,
                })
            }),
            attachments: described(attachments, voice),
            sticker_ids: stickers
                .iter()
                .filter_map(|sticker| Some(sticker.id?.to_string()))
                .collect(),
            poll: None,
        };
        let endpoint = if files.is_empty() {
            Endpoint::CreateMessage { channel, message }
        } else {
            Endpoint::UploadMessage {
                channel,
                message: Box::new(message),
                files,
            }
        };
        Ok(self.request(endpoint).await?.json()?)
    }
}

fn described(mut attachments: Vec<UploadedFile>, voice: Option<VoiceClip>) -> Vec<UploadedFile> {
    if let (Some(clip), Some(only)) = (voice, attachments.first_mut()) {
        only.duration_secs = Some(clip.seconds);
        only.waveform = Some(STANDARD.encode(clip.waveform));
    }
    attachments
}

pub(super) async fn read_files(outgoing: Vec<OutgoingFile>) -> Result<Vec<Upload>, Error> {
    let mut files = Vec::with_capacity(outgoing.len());
    for OutgoingFile { name, source, .. } in outgoing {
        let bytes = match source {
            FileSource::Disk(path) => match tokio::fs::read(&path).await {
                Ok(bytes) => bytes,
                Err(error) => return Err(Error::UnreadableFile { name, error }),
            },
            FileSource::Memory { bytes, .. } => bytes.to_vec(),
        };
        files.push(Upload { name, bytes });
    }
    Ok(files)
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
