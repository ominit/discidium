use std::time::{Duration, Instant};

use discidium_http::{CommandScope, Endpoint};
use discidium_model::{ChannelId, GuildId, Message, MessageId};
use serde_json::{Value, json};
use tracing::debug;

use super::{AccountKind, Arc, ClientEvent, PoisonError, Session, now_ms};
use crate::AppCommand;
use crate::commands::read_index;

const MESSAGE_COMPONENT: u8 = 3;
const BUTTON: u8 = 2;
const APPLICATION_COMMAND: u8 = 2;
const MODAL_SUBMIT: u8 = 5;
const RETRY_AFTER: Duration = Duration::from_mins(1);

impl Session {
    fn message(&self, channel: ChannelId, message: MessageId) -> Option<Message> {
        self.cache()
            .messages(channel)
            .and_then(|messages| messages.get(message))
            .map(|entry| entry.message.clone())
    }

    pub fn vote(&self, channel: ChannelId, message: MessageId, answer: u32) {
        if self.refuse_bot("vote") {
            return;
        }
        let Some(poll) = self
            .message(channel, message)
            .and_then(|message| message.poll)
        else {
            return;
        };
        let before = poll.my_votes();
        let mut answers = before.clone();
        if answers.contains(&answer) {
            answers.retain(|mine| *mine != answer);
        } else if poll.allow_multiselect {
            answers.push(answer);
        } else {
            answers = vec![answer];
        }
        self.shared
            .cache_mut()
            .set_my_votes(channel, message, &answers);
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            let voted = shared
                .request(Endpoint::VotePoll {
                    channel,
                    message,
                    answers,
                })
                .await;
            if let Err(error) = voted {
                shared.cache_mut().set_my_votes(channel, message, &before);
                shared.publish(&ClientEvent::RequestFailed {
                    action: "vote".to_owned(),
                    error: error.to_string(),
                });
            }
        });
    }

    pub fn press_button(&self, channel: ChannelId, message: MessageId, custom_id: &str) {
        let data = json!({ "component_type": BUTTON, "custom_id": custom_id });
        self.use_component(channel, message, &data, "use that button");
    }

    pub fn choose(
        &self,
        channel: ChannelId,
        message: MessageId,
        menu: (u64, &str),
        values: &[Value],
    ) {
        let (kind, custom_id) = menu;
        let data = json!({
            "component_type": kind,
            "custom_id": custom_id,
            "type": kind,
            "values": values,
        });
        self.use_component(channel, message, &data, "make that choice");
    }

    fn use_component(
        &self,
        channel: ChannelId,
        message: MessageId,
        data: &Value,
        action: &'static str,
    ) {
        if self.refuse_bot(action) {
            return;
        }
        let Some(used) = self.message(channel, message) else {
            return;
        };
        let interaction = json!({
            "type": MESSAGE_COMPONENT,
            "nonce": MessageId::from_timestamp_ms(now_ms()),
            "guild_id": self.guild_of(channel),
            "channel_id": channel,
            "message_flags": used.flags,
            "message_id": message,
            "application_id": used.application_id.unwrap_or_else(|| used.author.id.cast()),
            "session_id": self.gateway_session(),
            "data": data,
        });
        self.background_request(Endpoint::Interact { interaction }, action);
    }

    pub fn run_command(
        &self,
        channel: ChannelId,
        command: &AppCommand,
        values: &[(String, Value)],
    ) {
        let mut interaction = json!({
            "type": APPLICATION_COMMAND,
            "application_id": command.application(),
        });
        if let Some(interaction) = interaction.as_object_mut() {
            if let Some(guild) = self.guild_of(channel) {
                interaction.insert("guild_id".to_owned(), json!(guild));
            }
            interaction.insert("channel_id".to_owned(), json!(channel));
            interaction.insert("session_id".to_owned(), json!(self.gateway_session()));
            interaction.insert("data".to_owned(), command.data(values));
            interaction.insert(
                "nonce".to_owned(),
                json!(MessageId::from_timestamp_ms(now_ms())),
            );
            interaction.insert("analytics_location".to_owned(), json!("slash_ui"));
        }
        self.background_request(Endpoint::Interact { interaction }, "run the command");
    }

    pub fn submit_form(&self, form: &Value, components: &[Value]) {
        let channel = form
            .get("channel_id")
            .and_then(Value::as_str)
            .and_then(|id| id.parse::<ChannelId>().ok());
        let interaction = json!({
            "type": MODAL_SUBMIT,
            "application_id": form.pointer("/application/id"),
            "guild_id": channel.and_then(|channel| self.guild_of(channel)),
            "channel_id": channel,
            "session_id": self.gateway_session(),
            "data": {
                "id": form.get("id"),
                "custom_id": form.get("custom_id"),
                "components": components,
            },
            "nonce": MessageId::from_timestamp_ms(now_ms()),
        });
        self.background_request(Endpoint::Interact { interaction }, "send the form");
    }

    pub fn load_commands(&self, channel: ChannelId) {
        if self.kind() == AccountKind::Bot {
            return;
        }
        let here = self.cache().command_scope(channel);
        for scope in [here, CommandScope::User] {
            if !self.should_ask(scope) {
                continue;
            }
            let shared = Arc::clone(&self.shared);
            self.runtime.spawn(async move {
                match shared.request(Endpoint::GetCommands { scope }).await {
                    Ok(response) => {
                        let index: Value = response.json().unwrap_or_default();
                        shared.cache_mut().set_commands(scope, read_index(&index));
                        shared.publish(&ClientEvent::CommandsLoaded { channel });
                    }
                    Err(error) => {
                        debug!(%error, "commands not loaded");
                        shared
                            .asked_commands
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .insert(scope, Some(Instant::now()));
                    }
                }
            });
        }
    }

    fn refuse_bot(&self, action: &str) -> bool {
        let bot = self.kind() == AccountKind::Bot;
        if bot {
            self.shared.publish(&ClientEvent::RequestFailed {
                action: action.to_owned(),
                error: "bot accounts aren't allowed to".to_owned(),
            });
        }
        bot
    }

    fn should_ask(&self, scope: CommandScope) -> bool {
        let mut asked = self
            .shared
            .asked_commands
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let wanted = match asked.get(&scope) {
            None => true,
            Some(failed) => failed.is_some_and(|failed| failed.elapsed() >= RETRY_AFTER),
        };
        if wanted {
            asked.insert(scope, None);
        }
        wanted
    }

    fn guild_of(&self, channel: ChannelId) -> Option<GuildId> {
        self.cache().channel(channel)?.guild_id
    }

    fn gateway_session(&self) -> Option<String> {
        self.shared
            .gateway_session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[cfg(test)]
mod tests;
