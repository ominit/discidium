use discidium_model::{Channel, Profile, ProfileUser};

use super::*;
use crate::Outgoing;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendFailure {
    pub error: String,
    pub pending: Option<(ChannelId, MessageId)>,
}

impl Session {
    pub fn load_profile(&self, user: UserId, guild: Option<GuildId>) -> bool {
        let asked = Instant::now();
        let wanted = self.shared.cache_mut().start_profile(user, guild, asked);
        if !wanted {
            return false;
        }
        let kind = self.kind();
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            match profile(&shared, kind, user, guild).await {
                Ok(profile) => {
                    shared.cache_mut().set_profile(user, guild, profile, asked);
                    shared.publish(&ClientEvent::ProfileLoaded { user });
                }
                Err(error) => {
                    debug!(%error, "profile not loaded");
                    if is_denied(&error) {
                        shared.cache_mut().profile_denied(user, guild, asked);
                        shared.publish(&ClientEvent::ProfileLoaded { user });
                    } else {
                        shared.cache_mut().profile_failed(user, guild, asked);
                    }
                }
            }
        });
        true
    }

    pub fn message_person(&self, user: UserId, content: String) {
        let session = self.clone();
        self.runtime.spawn(async move {
            let failure = session.deliver(user, content.clone()).await.err();
            session.shared.publish(&ClientEvent::PersonMessaged {
                user,
                content,
                failure,
            });
        });
    }

    async fn deliver(&self, user: UserId, content: String) -> Result<(), SendFailure> {
        let known = self.cache().direct_channel(user);
        let channel = match known {
            Some(channel) => channel,
            None => conversation(&self.shared, vec![user])
                .await
                .map_err(|error| SendFailure {
                    error: error.to_string(),
                    pending: None,
                })?,
        };
        let (nonce, sending) = self.post(Outgoing::new(channel, content));
        sending.await.map_err(|error| SendFailure {
            error,
            pending: Some((channel, nonce)),
        })
    }
}

const fn is_denied(error: &Error) -> bool {
    matches!(
        error,
        Error::Http(discidium_http::Error::Api {
            status: 403 | 404,
            ..
        })
    )
}

async fn profile(
    shared: &Shared,
    kind: AccountKind,
    user: UserId,
    guild: Option<GuildId>,
) -> Result<Profile, Error> {
    match kind {
        AccountKind::User => Ok(shared
            .request(Endpoint::GetProfile { user, guild })
            .await?
            .json()?),
        AccountKind::Bot => Ok(shared
            .request(Endpoint::GetUser { user })
            .await?
            .json::<ProfileUser>()?
            .into()),
    }
}

pub(super) async fn conversation(
    shared: &Shared,
    recipients: Vec<UserId>,
) -> Result<ChannelId, Error> {
    let channel: Channel = shared
        .request(Endpoint::OpenDm { recipients })
        .await?
        .json()?;
    let id = channel.id;
    shared
        .cache_mut()
        .apply(&Event::ChannelCreate(Box::new(channel)));
    Ok(id)
}

#[cfg(test)]
mod tests;
