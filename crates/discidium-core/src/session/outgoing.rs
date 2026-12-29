use std::sync::{Arc, PoisonError};
use std::time::Duration;

use discidium_http::{CreateMessage, Endpoint, MessageReference};
use discidium_model::{ChannelId, Message, MessageId};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::task::AbortHandle;
use tokio::time::{Instant, sleep};
use tracing::debug;

use super::{ClientEvent, Error, Session, Shared, now_ms};

const DISCORD_EPOCH_MS: u64 = 1_420_070_400_000;
const DAY_MS: u64 = 24 * 60 * 60 * 1000;
const TYPING_REPEAT: Duration = Duration::from_secs(8);
const TYPING_DELAY: Duration = Duration::from_millis(1500);
const FORWARD: u8 = 1;
const TYPING_CROWD: usize = 5;

pub struct Typing {
    channel: ChannelId,
    started: Instant,
    waiting: Option<AbortHandle>,
}

#[derive(Deserialize)]
struct Pins {
    items: Vec<Pin>,
}

#[derive(Deserialize)]
struct Pin {
    message: Value,
}

impl Session {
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
        self.acknowledge(channel, true);
    }

    pub fn ack_visible(&self, channel: ChannelId) -> bool {
        self.acknowledge(channel, false)
    }

    fn acknowledge(&self, channel: ChannelId, explicit: bool) -> bool {
        let (message, flags) = {
            let mut cache = self.shared.cache_mut();
            if !explicit && !cache.can_ack_visible(channel) {
                return false;
            }
            let Some(message) = cache.mark_read(channel) else {
                return true;
            };
            (message, cache.changed_read_flags(channel))
        };
        if !self.capabilities().server_read_state {
            return true;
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
        true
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
                    let mut cache = shared.cache_mut();
                    if cache.pins(channel).is_none()
                        || matches!(
                            error,
                            Error::Http(discidium_http::Error::Api {
                                status: 403 | 404,
                                ..
                            })
                        )
                    {
                        cache.set_pins(channel, Vec::new());
                    }
                    drop(cache);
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

#[cfg(test)]
mod tests;
