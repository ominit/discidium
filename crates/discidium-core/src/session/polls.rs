use std::sync::Arc;

use discidium_http::{CreateMessage, Endpoint};
use discidium_model::{ChannelId, Message, MessageId, ReactionEmoji};
use serde_json::{Value, json};
use tracing::debug;

use super::{ClientEvent, Session, now_ms};

const USUAL_LAYOUT: u8 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewPoll {
    pub question: String,
    pub answers: Vec<(String, Option<ReactionEmoji>)>,
    pub hours: u32,
    pub several: bool,
}

impl NewPoll {
    fn body(&self) -> Value {
        let answers: Vec<Value> = self
            .answers
            .iter()
            .map(|(text, emoji)| {
                let mut media = json!({ "text": text });
                if let (Some(emoji), Some(media)) = (emoji, media.as_object_mut()) {
                    let emoji = match emoji.id {
                        Some(id) => json!({ "id": id }),
                        None => json!({ "name": emoji.name }),
                    };
                    media.insert("emoji".to_owned(), emoji);
                }
                json!({ "poll_media": media })
            })
            .collect();
        json!({
            "question": { "text": self.question },
            "answers": answers,
            "allow_multiselect": self.several,
            "duration": self.hours,
            "layout_type": USUAL_LAYOUT,
        })
    }
}

impl Session {
    pub fn send_poll(&self, channel: ChannelId, poll: &NewPoll) {
        let message = CreateMessage {
            mobile_network_type: self.shared.network_type(),
            content: String::new(),
            nonce: Some(MessageId::from_timestamp_ms(now_ms()).to_string()),
            tts: false,
            flags: 0,
            message_reference: None,
            allowed_mentions: None,
            attachments: Vec::new(),
            sticker_ids: Vec::new(),
            poll: Some(Box::new(poll.body())),
        };
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            let sent = shared
                .request(Endpoint::CreateMessage { channel, message })
                .await;
            let problem = match sent {
                Ok(response) => {
                    match response.json::<Message>() {
                        Ok(message) => shared.cache_mut().confirm_sent(message),
                        Err(error) => debug!(%error, "sent poll did not parse"),
                    }
                    None
                }
                Err(error) => Some(error.to_string()),
            };
            shared.publish(&ClientEvent::PollSent { problem });
        });
    }

    pub fn end_poll(&self, channel: ChannelId, message: MessageId) {
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            match shared
                .request(Endpoint::ExpirePoll { channel, message })
                .await
            {
                Ok(response) => match response.json::<Message>() {
                    Ok(message) => shared.cache_mut().confirm_sent(message),
                    Err(error) => debug!(%error, "ended poll did not parse"),
                },
                Err(error) => shared.publish(&ClientEvent::RequestFailed {
                    action: "end the poll".to_owned(),
                    error: error.to_string(),
                }),
            }
        });
    }
}

#[cfg(test)]
mod tests;
