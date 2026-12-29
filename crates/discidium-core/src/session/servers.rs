use discidium_http::{BANS_PAGE, Check, CheckMethod, ServerRequest};
use discidium_model::{Ban, Invite};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::sync::oneshot;

use super::*;
use crate::Listing;

const CAPTCHA_ROUNDS: usize = 3;
const NO_SECOND_FACTOR: u64 = 60_003;
const CHECK_HEADER: &str = "x-discord-mfa-authorization";

static NEXT_ACTION: AtomicU64 = AtomicU64::new(1);

pub(super) fn next_action() -> ActionId {
    NEXT_ACTION.fetch_add(1, Ordering::Relaxed)
}

pub type ActionId = u64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckRequest {
    pub id: ActionId,
    pub action: &'static str,
    pub check: Check,
}

#[derive(Clone, Debug)]
pub enum ServerEvent {
    ListFailed,
    Finished {
        id: ActionId,
        action: &'static str,
        result: Result<(), String>,
    },
    InviteReady {
        id: ActionId,
        invite: Box<Invite>,
    },
    ServerReady {
        guild: GuildId,
    },
    RoleReady {
        guild: GuildId,
        role: discidium_model::RoleId,
    },
    CheckNeeded(CheckRequest),
    CheckTexted {
        phone: String,
    },
    CheckFailed {
        error: String,
    },
    CheckPassed,
}

pub(super) struct Waiting {
    id: ActionId,
    check: Check,
    answer: oneshot::Sender<String>,
}

#[derive(Default)]
pub(super) struct Checks {
    waiting: Mutex<Option<Waiting>>,
    turn: tokio::sync::Mutex<()>,
}

#[derive(Deserialize)]
struct Made {
    id: GuildId,
}

#[derive(Deserialize)]
struct Passed {
    token: String,
}

#[derive(Deserialize)]
struct Texted {
    phone: String,
}

pub(super) const fn wording(request: &ServerRequest) -> &'static str {
    match request {
        ServerRequest::Invites { .. } => "load the invites",
        ServerRequest::CreateInvite { .. } => "create the invite",
        ServerRequest::RevokeInvite { .. } => "revoke the invite",
        ServerRequest::Kick { .. } => "kick them",
        ServerRequest::Ban { .. } => "ban them",
        ServerRequest::Unban { .. } => "unban them",
        ServerRequest::Bans { .. } => "load the bans",
        ServerRequest::ChangeMember { .. } => "change the member",
        ServerRequest::ChangeOwnNickname { .. } => "change your nickname",
        ServerRequest::SetRole { .. } => "change their roles",
        ServerRequest::CreateChannel { .. } => "create the channel",
        ServerRequest::EditChannel { .. } => "save the channel",
        ServerRequest::DeleteChannel { .. } => "delete the channel",
        ServerRequest::ArrangeChannels { .. } => "move the channel",
        ServerRequest::CreateServer { .. } => "create the server",
        ServerRequest::EditServer { .. } => "save the server",
        ServerRequest::DeleteServer { .. } => "delete the server",
        ServerRequest::CreateRole { .. } => "create the role",
        ServerRequest::EditRole { .. } => "save the role",
        ServerRequest::ArrangeRoles { .. } => "move the role",
        ServerRequest::DeleteRole { .. } => "delete the role",
        ServerRequest::SetOverwrite { .. } | ServerRequest::RemoveOverwrite { .. } => {
            "change the channel's permissions"
        }
    }
}

fn explained(error: &Error) -> String {
    let refused = matches!(
        error,
        Error::Http(discidium_http::Error::Api {
            code: Some(NO_SECOND_FACTOR),
            ..
        })
    );
    if refused {
        "this server only lets people with two-factor authentication do that. Turn it on in the official Discord app first".to_owned()
    } else {
        error.to_string()
    }
}

fn readable<T: DeserializeOwned>(response: &Response) -> Result<Vec<T>, Error> {
    Ok(response
        .json::<Vec<Value>>()?
        .into_iter()
        .filter_map(|item| serde_json::from_value(item).ok())
        .collect())
}

impl Shared {
    pub(super) fn note_slow_mode(&self, channel: ChannelId, error: &Error) {
        if let Error::Http(discidium_http::Error::Slowmode { retry_after }) = error {
            self.cache_mut().hold_sending(channel, *retry_after);
        }
    }

    async fn second_factor(
        &self,
        id: ActionId,
        action: &'static str,
        check: Check,
    ) -> Result<String, Error> {
        let _turn = self.checks.turn.lock().await;
        let (answer, answered) = oneshot::channel();
        *self.waiting_check() = Some(Waiting {
            id,
            check: check.clone(),
            answer,
        });
        self.publish(&ClientEvent::Server(ServerEvent::CheckNeeded(
            CheckRequest { id, action, check },
        )));
        answered.await.map_err(|_dropped| Error::Cancelled)
    }

    fn waiting_check(&self) -> std::sync::MutexGuard<'_, Option<Waiting>> {
        self.checks
            .waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn require_online(&self) -> Result<(), Error> {
        if self.cached_only.load(Ordering::Acquire) {
            return Err(Error::Offline);
        }
        Ok(())
    }

    pub(super) async fn request_checked(
        &self,
        id: ActionId,
        action: &'static str,
        endpoint: Endpoint,
    ) -> Result<Response, Error> {
        self.require_online()?;
        let endpoint = self.middleware.run_request(endpoint).await?;
        let mut solved = Vec::new();
        let mut verified = None;
        let mut captchas = 0;
        loop {
            let mut answers = std::mem::take(&mut solved);
            answers.extend(verified.clone());
            self.require_online()?;
            match self.http.execute_with(&endpoint, &answers).await {
                Err(discidium_http::Error::Captcha(captcha)) if captchas < CAPTCHA_ROUNDS => {
                    let Some(solve) = &self.solve_captcha else {
                        return Err(discidium_http::Error::Captcha(captcha).into());
                    };
                    captchas += 1;
                    let key = solve((*captcha).clone()).await?;
                    solved = captcha.answered(key);
                }
                Err(discidium_http::Error::CheckNeeded(check)) if verified.is_none() => {
                    let token = self.second_factor(id, action, *check).await?;
                    verified = Some((CHECK_HEADER, token));
                }
                other => return Ok(other?),
            }
        }
    }

    async fn message_person(
        &self,
        user: UserId,
        known: Option<ChannelId>,
        content: String,
    ) -> Result<(), Error> {
        let channel = match known {
            Some(channel) => channel,
            None => {
                let opened: discidium_model::Channel = self
                    .request(Endpoint::OpenDm {
                        recipients: vec![user],
                    })
                    .await?
                    .json()?;
                let channel = opened.id;
                self.cache_mut()
                    .apply(&Event::ChannelCreate(Box::new(opened)));
                channel
            }
        };
        let message = CreateMessage {
            mobile_network_type: self.network_type(),
            content,
            nonce: Some(MessageId::from_timestamp_ms(now_ms()).to_string()),
            tts: false,
            flags: 0,
            message_reference: None,
            allowed_mentions: None,
            attachments: Vec::new(),
            sticker_ids: Vec::new(),
            poll: None,
        };
        let sent: Message = self
            .request(Endpoint::CreateMessage { channel, message })
            .await?
            .json()?;
        self.cache_mut().confirm_sent(sent);
        Ok(())
    }

    fn absorb(
        &self,
        id: ActionId,
        request: &ServerRequest,
        reason: Option<String>,
        response: &Response,
    ) -> Result<(), Error> {
        match request {
            ServerRequest::Invites { guild } => {
                let invites = readable(response)?;
                self.cache_mut()
                    .set_invites(*guild, Listing::Ready(invites));
            }
            ServerRequest::CreateInvite { .. } => {
                let invite: Invite = response.json()?;
                self.cache_mut().add_invite(&invite);
                self.publish(&ClientEvent::Server(ServerEvent::InviteReady {
                    id,
                    invite: Box::new(invite),
                }));
            }
            ServerRequest::RevokeInvite { guild, code } => {
                self.cache_mut().remove_invite(*guild, code);
            }
            ServerRequest::Bans { guild, .. } => {
                let bans: Vec<Ban> = readable(response)?;
                let more = bans.len() >= BANS_PAGE;
                self.cache_mut().add_bans(*guild, bans, more);
            }
            ServerRequest::Ban { guild, user, .. } => {
                let mut cache = self.cache_mut();
                cache.explain_ban(*guild, *user, reason);
                cache.member_left(*guild, *user);
            }
            ServerRequest::Kick { guild, user } => self.cache_mut().member_left(*guild, *user),
            ServerRequest::ChangeMember { guild, .. }
            | ServerRequest::ChangeOwnNickname { guild, .. } => {
                let member: discidium_model::Member = response.json()?;
                self.cache_mut().member_changed(*guild, &member);
            }
            ServerRequest::SetRole {
                guild,
                user,
                role,
                given,
            } => self.cache_mut().role_changed(*guild, *user, *role, *given),
            ServerRequest::CreateChannel { .. } => {
                let channel: discidium_model::Channel = response.json()?;
                let (channel_id, opens) = (channel.id, channel.kind.has_text());
                self.cache_mut()
                    .apply(&Event::ChannelCreate(Box::new(channel)));
                if opens {
                    self.publish(&ClientEvent::ChannelOpened {
                        channel: channel_id,
                    });
                }
            }
            ServerRequest::EditChannel { .. } => {
                let channel: discidium_model::Channel = response.json()?;
                self.cache_mut()
                    .apply(&Event::ChannelUpdate(Box::new(channel)));
            }
            ServerRequest::CreateServer { .. } => {
                let made: Made = response.json()?;
                self.publish(&ClientEvent::Server(ServerEvent::ServerReady {
                    guild: made.id,
                }));
            }
            ServerRequest::CreateRole { guild } => {
                let role: discidium_model::Role = response.json()?;
                let (guild, id) = (*guild, role.id);
                self.cache_mut().apply(&Event::GuildRoleCreate(Box::new(
                    discidium_model::gateway::GuildRole {
                        guild_id: guild,
                        role,
                    },
                )));
                self.publish(&ClientEvent::Server(ServerEvent::RoleReady {
                    guild,
                    role: id,
                }));
            }
            ServerRequest::EditRole { guild, .. } => {
                let role: discidium_model::Role = response.json()?;
                self.cache_mut().apply(&Event::GuildRoleUpdate(Box::new(
                    discidium_model::gateway::GuildRole {
                        guild_id: *guild,
                        role,
                    },
                )));
            }
            ServerRequest::Unban { .. }
            | ServerRequest::EditServer { .. }
            | ServerRequest::DeleteServer { .. }
            | ServerRequest::ArrangeRoles { .. }
            | ServerRequest::DeleteRole { .. }
            | ServerRequest::DeleteChannel { .. }
            | ServerRequest::ArrangeChannels { .. }
            | ServerRequest::SetOverwrite { .. }
            | ServerRequest::RemoveOverwrite { .. } => {}
        }
        Ok(())
    }

    fn list_failed(&self, request: &ServerRequest, error: &str) -> bool {
        let mut cache = self.cache_mut();
        if let ServerRequest::Invites { guild } = request {
            cache.set_invites(*guild, Listing::Failed(error.to_owned()));
        } else if let ServerRequest::Bans { guild, after: None } = request {
            cache.set_bans(*guild, Listing::Failed(error.to_owned()));
        } else {
            return false;
        }
        drop(cache);
        true
    }
}

impl Session {
    pub fn manage(&self, request: ServerRequest, reason: Option<String>) -> ActionId {
        let id = next_action();
        let action = wording(&request);
        if let Err(error) = self.shared.require_online() {
            self.shared
                .publish(&ClientEvent::Server(ServerEvent::Finished {
                    id,
                    action,
                    result: Err(error.to_string()),
                }));
            return id;
        }
        if let ServerRequest::Invites { guild } = request {
            self.shared.cache_mut().set_invites(guild, Listing::Loading);
        } else if let ServerRequest::Bans { guild, after: None } = request {
            self.shared.cache_mut().set_bans(guild, Listing::Loading);
        }
        let reason = reason
            .map(|reason| reason.trim().to_owned())
            .filter(|reason| !reason.is_empty());
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            let endpoint = Endpoint::Server {
                request: request.clone(),
                reason: reason.clone(),
            };
            let result = shared
                .request_checked(id, action, endpoint)
                .await
                .and_then(|response| shared.absorb(id, &request, reason, &response))
                .map_err(|error| explained(&error));
            if let Err(error) = &result
                && shared.list_failed(&request, error)
            {
                shared.publish(&ClientEvent::Server(ServerEvent::ListFailed));
                return;
            }
            shared.publish(&ClientEvent::Server(ServerEvent::Finished {
                id,
                action,
                result,
            }));
        });
        id
    }

    pub fn load_invites(&self, guild: GuildId) {
        self.manage(ServerRequest::Invites { guild }, None);
    }

    pub fn load_bans(&self, guild: GuildId, after: Option<UserId>) {
        self.manage(ServerRequest::Bans { guild, after }, None);
    }

    pub fn send_to_person(&self, user: UserId, content: String) -> ActionId {
        let id = next_action();
        let shared = Arc::clone(&self.shared);
        let known = self.cache().direct_channel(user);
        self.runtime.spawn(async move {
            let result = shared
                .message_person(user, known, content)
                .await
                .map_err(|error| error.to_string());
            shared.publish(&ClientEvent::Server(ServerEvent::Finished {
                id,
                action: "send the invite",
                result,
            }));
        });
        id
    }

    pub fn answer_check(&self, method: CheckMethod, code: String) {
        self.with_ticket(async move |shared, ticket| {
            let endpoint = Endpoint::FinishCheck {
                ticket,
                method,
                code,
            };
            let passed: Passed = shared.request(endpoint).await?.json()?;
            let waiting = shared.waiting_check().take();
            if let Some(waiting) = waiting {
                let _ = waiting.answer.send(passed.token);
            }
            Ok(ServerEvent::CheckPassed)
        });
    }

    pub fn text_check_code(&self) {
        self.with_ticket(async move |shared, ticket| {
            let texted: Texted = shared
                .request(Endpoint::TextCheckCode { ticket })
                .await?
                .json()?;
            Ok(ServerEvent::CheckTexted {
                phone: texted.phone,
            })
        });
    }

    fn with_ticket<F>(&self, ask: impl FnOnce(Arc<Shared>, String) -> F)
    where
        F: Future<Output = Result<ServerEvent, Error>> + Send + 'static,
    {
        let waiting = self
            .shared
            .waiting_check()
            .as_ref()
            .map(|waiting| waiting.check.ticket.clone());
        let Some(ticket) = waiting else {
            return;
        };
        let shared = Arc::clone(&self.shared);
        let answer = ask(Arc::clone(&shared), ticket);
        self.runtime.spawn(async move {
            let event = answer
                .await
                .unwrap_or_else(|error| ServerEvent::CheckFailed {
                    error: error.to_string(),
                });
            shared.publish(&ClientEvent::Server(event));
        });
    }

    pub fn cancel_check(&self, id: ActionId) {
        self.shared
            .waiting_check()
            .take_if(|waiting| waiting.id == id);
    }
}

#[cfg(test)]
mod tests;
