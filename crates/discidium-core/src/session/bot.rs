use std::sync::Arc;

use discidium_http::Endpoint;
use discidium_model::gateway::{Command, RequestGuildMembers};
use discidium_model::{Channel, ChannelId, GuildId};
use serde::Deserialize;
use tracing::debug;

use super::{ClientEvent, Error, Session, Shared};
use crate::BotAccess;

const MEMBERS_INTENT: u64 = 1 << 1;
const PRESENCES_INTENT: u64 = 1 << 8;
const PRESENCES_FLAGS: u64 = (1 << 12) | (1 << 13);
const MEMBERS_FLAGS: u64 = (1 << 14) | (1 << 15);

#[derive(Deserialize)]
struct Application {
    #[serde(default)]
    flags: u64,
}

pub(super) async fn allowed_intents(shared: &Shared) -> u64 {
    let flags = match application(shared).await {
        Ok(application) => application.flags,
        Err(error) => {
            debug!(%error, "could not read what this bot may see");
            0
        }
    };
    let access = BotAccess {
        members: flags & MEMBERS_FLAGS != 0,
        presences: flags & PRESENCES_FLAGS != 0,
    };
    shared.cache_mut().set_bot_access(access);
    let mut intents = 0;
    if access.members {
        intents |= MEMBERS_INTENT;
    }
    if access.presences {
        intents |= PRESENCES_INTENT;
    }
    intents
}

async fn application(shared: &Shared) -> Result<Application, Error> {
    Ok(shared.request(Endpoint::CurrentApplication).await?.json()?)
}

async fn channel(shared: &Shared, channel: ChannelId) -> Result<Channel, Error> {
    Ok(shared
        .request(Endpoint::GetChannel { channel })
        .await?
        .json()?)
}

impl Session {
    pub(super) fn request_members(&self, guild: GuildId) {
        let presences = {
            let mut cache = self.shared.cache_mut();
            if !cache.ask_members(guild) {
                return;
            }
            cache.bot_access().is_some_and(|access| access.presences)
        };
        let command = Command::RequestGuildMembers(RequestGuildMembers {
            guild_id: guild,
            query: Some(String::new()),
            limit: 0,
            presences,
        });
        if let Err(error) = self.send_command(command) {
            debug!(%error, "member list not requested");
        }
    }

    pub fn restore_conversations(&self, channels: Vec<ChannelId>) {
        let shared = Arc::clone(&self.shared);
        let token = shared.cache_mut().begin_conversations(&channels);
        self.runtime.spawn(async move {
            for id in channels {
                if restore_dm(&shared, &token, id).await {
                    shared.publish(&ClientEvent::ConversationRestored { channel: id });
                }
            }
            if shared.cache_mut().finish_conversations(&token) {
                shared.publish(&ClientEvent::ConversationsRestored);
            }
        });
    }
}

async fn restore_dm(shared: &Shared, token: &Arc<()>, id: ChannelId) -> bool {
    if !shared.cache().restoring_dm(token, id) {
        return false;
    }
    let known = shared.cache().channel(id).is_some();
    let info = if known {
        None
    } else {
        match channel(shared, id).await {
            Ok(info) => Some(info),
            Err(error) => {
                debug!(%error, "conversation not restored");
                if !matches!(
                    error,
                    Error::Http(discidium_http::Error::Api {
                        status: 403 | 404,
                        ..
                    })
                ) && shared.cache().channel(id).is_none()
                {
                    return false;
                }
                None
            }
        }
    };
    shared.cache_mut().finish_dm(token, id, info)
}

#[cfg(test)]
mod tests;
