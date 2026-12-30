use std::collections::VecDeque;
use std::time::Duration;

use discidium_model::gateway::{
    Command, Event, Hello, Identify, Opcode, Payload, Resume, TimeSpent,
};
use discidium_model::traffic::Traffic;
use discidium_net::WebSocket;
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use serde_json::value::RawValue;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::time::{Instant, sleep_until, timeout};
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tracing::{debug, warn};

use crate::attention::{Activity, AttentionFeed, Reasons, qos_token};
use crate::limiter::Limiter;
use crate::{Config, GatewayEvent, Inflater};

const HELLO_TIMEOUT: Duration = Duration::from_secs(30);
const SEND_LIMIT: usize = 110;
const SEND_WINDOW: Duration = Duration::from_mins(1);
const RESUMABLE_CLOSE: u16 = 4000;
const HANG_UP_WITHIN: Duration = Duration::from_secs(5);

struct Session {
    id: String,
    resume_url: Option<String>,
    seq: u64,
}

enum Outcome {
    Shutdown,
    Fatal { code: u16, reason: String },
    Reconnect(Reconnect),
}

struct Reconnect {
    reason: String,
    resumable: bool,
    healthy: bool,
    invalid_session: bool,
}

impl Reconnect {
    fn resumable(reason: impl Into<String>, healthy: bool) -> Self {
        Self {
            reason: reason.into(),
            resumable: true,
            healthy,
            invalid_session: false,
        }
    }
}

pub async fn run(
    config: Config,
    mut commands: UnboundedReceiver<Command>,
    events: UnboundedSender<GatewayEvent>,
) {
    let mut session = None;
    let mut derived_qos = None;
    let mut reported_session = None;
    let mut failures: u32 = 0;
    loop {
        let outcome = connect_once(
            &config,
            &mut session,
            &mut derived_qos,
            &mut reported_session,
            &mut commands,
            &events,
        )
        .await;
        let reconnect = match outcome {
            Outcome::Shutdown => return,
            Outcome::Fatal { code, reason } => {
                let _ = events.send(GatewayEvent::Fatal { code, reason });
                return;
            }
            Outcome::Reconnect(reconnect) => reconnect,
        };
        if !reconnect.resumable {
            session = None;
        }
        failures = if reconnect.healthy {
            0
        } else {
            failures.saturating_add(1)
        };
        debug!(reason = %reconnect.reason, resumable = reconnect.resumable, "gateway disconnected");
        if events
            .send(GatewayEvent::Disconnected {
                reason: reconnect.reason,
                resumable: reconnect.resumable,
            })
            .is_err()
        {
            return;
        }
        let delay = if reconnect.invalid_session {
            Duration::from_millis(fastrand::u64(1_000..5_000))
        } else {
            backoff(failures, config.max_backoff)
        };
        if !wait_while_disconnected(delay, &mut commands).await {
            return;
        }
    }
}

fn backoff(failures: u32, max: Duration) -> Duration {
    if failures == 0 {
        return Duration::ZERO;
    }
    let base = Duration::from_secs(1).saturating_mul(1 << failures.min(16).saturating_sub(1));
    let capped = base.min(max);
    capped.mul_f64(fastrand::f64().mul_add(0.5, 0.75)).min(max)
}

async fn wait_while_disconnected(
    delay: Duration,
    commands: &mut UnboundedReceiver<Command>,
) -> bool {
    let deadline = Instant::now() + delay;
    loop {
        tokio::select! {
            () = sleep_until(deadline) => return true,
            command = commands.recv() => match command {
                None => return false,
                Some(command) => warn!(op = ?command.opcode(), "dropped a gateway command while disconnected"),
            },
        }
    }
}

fn url_for(config: &Config, session: Option<&Session>) -> String {
    let base = session
        .and_then(|session| session.resume_url.as_deref())
        .unwrap_or(&config.url)
        .trim_end_matches('/');
    let compress = if config.compress {
        "&compress=zlib-stream"
    } else {
        ""
    };
    format!("{base}/?v={}&encoding=json{compress}", config.version)
}

async fn connect_once(
    config: &Config,
    session: &mut Option<Session>,
    derived_qos: &mut Option<String>,
    reported_session: &mut Option<String>,
    commands: &mut UnboundedReceiver<Command>,
    events: &UnboundedSender<GatewayEvent>,
) -> Outcome {
    let url = url_for(config, session.as_ref());
    let mut socket = match config.transport.websocket(&url).await {
        Ok(socket) => socket,
        Err(error) => {
            return Outcome::Reconnect(Reconnect::resumable(
                format!("connect failed: {error}"),
                false,
            ));
        }
    };
    if let Some(tap) = &config.tap {
        tap.record(Traffic::GatewayConnected { url: &url });
    }
    let mut connection = Connection {
        config,
        socket: &mut socket,
        inflater: Inflater::default(),
        limiter: Limiter::new(SEND_LIMIT, SEND_WINDOW),
        pending: VecDeque::new(),
        healthy: false,
        activity: Activity::new(
            config
                .attention
                .as_ref()
                .map(AttentionFeed::reasons)
                .unwrap_or_default(),
        ),
        reported_session,
        derived_qos,
    };
    let outcome = connection.drive(session, commands, events).await;
    let code = match &outcome {
        Outcome::Shutdown => CloseCode::Normal,
        Outcome::Fatal { .. } | Outcome::Reconnect(_) => CloseCode::from(RESUMABLE_CLOSE),
    };
    let _ = socket
        .close(Some(CloseFrame {
            code,
            reason: "".into(),
        }))
        .await;
    if matches!(outcome, Outcome::Shutdown) {
        let hung_up = async { while let Some(Ok(_)) = socket.next().await {} };
        let _ = timeout(HANG_UP_WITHIN, hung_up).await;
    }
    outcome
}

struct Connection<'a> {
    config: &'a Config,
    socket: &'a mut WebSocket,
    inflater: Inflater,
    limiter: Limiter,
    pending: VecDeque<Command>,
    healthy: bool,
    activity: Activity,
    reported_session: &'a mut Option<String>,
    derived_qos: &'a mut Option<String>,
}

enum Flow {
    Continue,
    Opened,
    HeartbeatNow,
    Acked,
    Stop(Outcome),
}

impl Connection<'_> {
    async fn drive(
        &mut self,
        session: &mut Option<Session>,
        commands: &mut UnboundedReceiver<Command>,
        events: &UnboundedSender<GatewayEvent>,
    ) -> Outcome {
        let interval = match self.wait_for_hello().await {
            Ok(interval) => interval,
            Err(outcome) => return outcome,
        };
        let first = interval.mul_f64(fastrand::f64());
        let mut next_heartbeat = Instant::now() + first;
        let mut acked = true;

        let hello_reply = match session.as_ref() {
            Some(session) => Command::Resume(Resume {
                token: self.config.identify.token.clone(),
                session_id: session.id.clone(),
                seq: session.seq,
            }),
            None => Command::Identify(Box::new(self.identify())),
        };
        if let Err(outcome) = self.write(&hello_reply).await {
            return outcome;
        }
        let mut attention = self.config.attention.clone();

        loop {
            let flush_at = self
                .pending
                .front()
                .and_then(|_| self.limiter.delay(Instant::now()))
                .map(|delay| Instant::now() + delay);
            tokio::select! {
                message = self.socket.next() => {
                    let flow = match message {
                        None => Flow::Stop(Outcome::Reconnect(Reconnect::resumable("the gateway closed the stream", self.healthy))),
                        Some(Err(error)) => Flow::Stop(Outcome::Reconnect(Reconnect::resumable(format!("socket error: {error}"), self.healthy))),
                        Some(Ok(message)) => self.receive(message, session, events),
                    };
                    match flow {
                        Flow::Continue => {}
                        Flow::Acked => acked = true,
                        Flow::Opened => {
                            if let Err(outcome) = self.report_session(session.as_ref()).await {
                                return outcome;
                            }
                        }
                        Flow::HeartbeatNow => {
                            if let Err(outcome) = self.heartbeat(session.as_ref()).await {
                                return outcome;
                            }
                        }
                        Flow::Stop(outcome) => return outcome,
                    }
                }
                () = sleep_until(next_heartbeat) => {
                    if !acked {
                        return Outcome::Reconnect(Reconnect::resumable("no heartbeat ack", self.healthy));
                    }
                    acked = false;
                    next_heartbeat += interval;
                    if let Err(outcome) = self.heartbeat(session.as_ref()).await {
                        return outcome;
                    }
                }
                now = next_attention(&mut attention) => {
                    let woke = self.activity.change(now);
                    if !self.healthy {
                        continue;
                    }
                    let reported = match self.report_session(session.as_ref()).await {
                        Ok(reported) => reported,
                        Err(outcome) => return outcome,
                    };
                    if woke
                        && !reported
                        && let Err(outcome) = self.heartbeat(session.as_ref()).await
                    {
                        return outcome;
                    }
                }
                command = commands.recv() => match command {
                    None => return Outcome::Shutdown,
                    Some(command) => {
                        self.pending.push_back(command);
                        if let Err(outcome) = self.flush().await {
                            return outcome;
                        }
                    }
                },
                () = sleep_until(flush_at.unwrap_or(next_heartbeat)), if flush_at.is_some() => {
                    if let Err(outcome) = self.flush().await {
                        return outcome;
                    }
                }
            }
        }
    }

    fn identify(&self) -> Identify {
        let mut identify = self.config.identify.clone();
        if let Some(feed) = &self.config.attention {
            let attention = feed.updates.borrow().clone();
            identify.qos_token = Some(qos_token(
                feed.reasons().active(),
                self.derived_qos.as_deref(),
            ));
            if let Some(properties) = identify.properties.as_object_mut() {
                properties.insert(
                    "client_app_state".to_owned(),
                    json!(if attention.active {
                        "focused"
                    } else {
                        "unfocused"
                    }),
                );
                if let Some(session) = attention.session {
                    properties.insert("client_heartbeat_session_id".to_owned(), json!(session.id));
                }
            }
        }
        identify
    }

    async fn heartbeat(&mut self, session: Option<&Session>) -> Result<(), Outcome> {
        let seq = session.map(|session| session.seq);
        let beat = if self.config.attention.is_some() {
            Command::QosHeartbeat(self.activity.heartbeat(seq.unwrap_or_default()))
        } else {
            Command::Heartbeat(seq)
        };
        self.write(&beat).await
    }

    async fn report_session(&mut self, session: Option<&Session>) -> Result<bool, Outcome> {
        let Some(feed) = &self.config.attention else {
            return Ok(false);
        };
        let Some(current) = feed.updates.borrow().session.clone() else {
            return Ok(false);
        };
        if self.reported_session.as_ref() == Some(&current.id) {
            return Ok(false);
        }
        *self.reported_session = Some(current.id.clone());
        let spent = Command::TimeSpent(TimeSpent {
            initialization_timestamp: current.started_ms,
            session_id: current.id,
            client_launch_id: feed.launch_id.clone(),
        });
        self.write(&spent).await?;
        self.heartbeat(session).await?;
        Ok(true)
    }

    async fn wait_for_hello(&mut self) -> Result<Duration, Outcome> {
        let deadline = Instant::now() + HELLO_TIMEOUT;
        loop {
            let message = match timeout(
                deadline.saturating_duration_since(Instant::now()),
                self.socket.next(),
            )
            .await
            {
                Err(_elapsed) => {
                    return Err(Outcome::Reconnect(Reconnect::resumable(
                        "no hello from the gateway",
                        false,
                    )));
                }
                Ok(None) => {
                    return Err(Outcome::Reconnect(Reconnect::resumable(
                        "the gateway closed before hello",
                        false,
                    )));
                }
                Ok(Some(Err(error))) => {
                    return Err(Outcome::Reconnect(Reconnect::resumable(
                        format!("socket error: {error}"),
                        false,
                    )));
                }
                Ok(Some(Ok(message))) => message,
            };
            if let WsMessage::Close(frame) = &message {
                return Err(close_outcome(frame.as_ref(), false));
            }
            let Some(text) = self.decode(message)? else {
                continue;
            };
            let Ok(payload) = Payload::parse(&text) else {
                warn!("unparseable payload before hello");
                continue;
            };
            if payload.opcode() == Opcode::Hello {
                return match payload.data::<Hello>() {
                    Ok(hello) => Ok(Duration::from_millis(hello.heartbeat_interval.max(1))),
                    Err(error) => Err(Outcome::Reconnect(Reconnect::resumable(
                        format!("bad hello: {error}"),
                        false,
                    ))),
                };
            }
        }
    }

    fn decode(&mut self, message: WsMessage) -> Result<Option<String>, Outcome> {
        let text = match message {
            WsMessage::Text(text) => Some(text.as_str().to_owned()),
            WsMessage::Binary(bytes) => {
                if self.config.compress {
                    self.inflater.push(&bytes).map_err(|error| {
                        Outcome::Reconnect(Reconnect {
                            reason: error.to_string(),
                            resumable: true,
                            healthy: self.healthy,
                            invalid_session: false,
                        })
                    })?
                } else {
                    String::from_utf8(bytes.to_vec()).ok()
                }
            }
            WsMessage::Ping(_) | WsMessage::Pong(_) | WsMessage::Close(_) | WsMessage::Frame(_) => {
                None
            }
        };
        if let (Some(text), Some(tap)) = (&text, &self.config.tap) {
            tap.record(Traffic::GatewayReceived(text));
        }
        Ok(text)
    }

    fn receive(
        &mut self,
        message: WsMessage,
        session: &mut Option<Session>,
        events: &UnboundedSender<GatewayEvent>,
    ) -> Flow {
        if let WsMessage::Close(frame) = &message {
            return Flow::Stop(close_outcome(frame.as_ref(), self.healthy));
        }
        let text = match self.decode(message) {
            Ok(Some(text)) => text,
            Ok(None) => return Flow::Continue,
            Err(outcome) => return Flow::Stop(outcome),
        };
        let payload = match Payload::parse(&text) {
            Ok(payload) => payload,
            Err(error) => {
                warn!(%error, "unparseable gateway payload");
                return Flow::Continue;
            }
        };
        match payload.opcode() {
            Opcode::Dispatch => self.dispatch(&payload, session, events),
            Opcode::Heartbeat => Flow::HeartbeatNow,
            Opcode::HeartbeatAck => Flow::Acked,
            Opcode::Reconnect => Flow::Stop(Outcome::Reconnect(Reconnect::resumable(
                "the gateway asked for a reconnect",
                self.healthy,
            ))),
            Opcode::InvalidSession => {
                let resumable = payload.data::<bool>().unwrap_or(false);
                Flow::Stop(Outcome::Reconnect(Reconnect {
                    reason: "invalid session".to_owned(),
                    resumable,
                    healthy: self.healthy,
                    invalid_session: true,
                }))
            }
            Opcode::Hello
            | Opcode::Identify
            | Opcode::PresenceUpdate
            | Opcode::VoiceStateUpdate
            | Opcode::Resume
            | Opcode::RequestGuildMembers
            | Opcode::QosHeartbeat
            | Opcode::TimeSpent
            | Opcode::Unknown(_) => Flow::Continue,
        }
    }

    fn dispatch(
        &mut self,
        payload: &Payload,
        session: &mut Option<Session>,
        events: &UnboundedSender<GatewayEvent>,
    ) -> Flow {
        let seq = payload.s.unwrap_or_default();
        if let (Some(session), Some(incoming)) = (session.as_mut(), payload.s) {
            if incoming <= session.seq {
                return Flow::Continue;
            }
            session.seq = incoming;
        }
        let Some(name) = payload.t.as_deref() else {
            return Flow::Continue;
        };
        let data = payload.d.as_deref().unwrap_or(RawValue::NULL);
        let event = Event::parse(name, data).unwrap_or_else(|error| {
            warn!(%error, event = name, "event did not match the model, passing it on raw");
            Event::unknown(name, data)
        });
        let mut opened = false;
        match &event {
            Event::Ready(ready) => {
                self.healthy = true;
                opened = true;
                *self.reported_session = None;
                self.derived_qos.clone_from(&ready.qos_token);
                *session = Some(Session {
                    id: ready.session_id.clone(),
                    resume_url: ready.resume_gateway_url.clone(),
                    seq,
                });
            }
            Event::Resumed => {
                opened = true;
                self.healthy = true;
            }
            Event::GuildCreate(_)
            | Event::GuildUpdate(_)
            | Event::GuildDelete { .. }
            | Event::GuildMemberAdd(_)
            | Event::GuildMemberUpdate(_)
            | Event::GuildMemberRemove(_)
            | Event::GuildMembersChunk(_)
            | Event::GuildRoleCreate(_)
            | Event::GuildRoleUpdate(_)
            | Event::GuildRoleDelete(_)
            | Event::GuildBanAdd(_)
            | Event::GuildBanRemove(_)
            | Event::InviteCreate(_)
            | Event::InviteDelete(_)
            | Event::ChannelCreate(_)
            | Event::ChannelUpdate(_)
            | Event::ChannelDelete(_)
            | Event::ThreadCreate(_)
            | Event::ThreadUpdate(_)
            | Event::ThreadDelete(_)
            | Event::ThreadListSync(_)
            | Event::ThreadMemberUpdate(_)
            | Event::ThreadMemberListUpdate(_)
            | Event::ThreadMembersUpdate(_)
            | Event::UserSettingsProtoUpdate(_)
            | Event::GuildEmojisUpdate(_)
            | Event::GuildStickersUpdate(_)
            | Event::RelationshipAdd(_)
            | Event::RelationshipUpdate(_)
            | Event::RelationshipRemove(_)
            | Event::VoiceStateUpdate(_)
            | Event::VoiceServerUpdate(_)
            | Event::CallCreate(_)
            | Event::CallUpdate(_)
            | Event::CallDelete(_)
            | Event::Stream(_)
            | Event::GuildSettingsUpdate(_)
            | Event::ChannelPinsUpdate(_)
            | Event::RecipientAdd(_)
            | Event::RecipientRemove(_)
            | Event::NoteUpdate(_)
            | Event::MessageCreate(_)
            | Event::MessageUpdate(_)
            | Event::MessageDelete(_)
            | Event::MessageDeleteBulk(_)
            | Event::MessageAck(_)
            | Event::MemberListUpdate(_)
            | Event::ReactionAdd(_)
            | Event::PollVote { .. }
            | Event::ReactionAddMany(_)
            | Event::ReactionRemove(_)
            | Event::ReactionRemoveAll(_)
            | Event::TypingStart(_)
            | Event::PresenceUpdate(_)
            | Event::SessionsReplace(_)
            | Event::PassiveUpdate(_)
            | Event::UserUpdate(_)
            | Event::RequiredAction(_)
            | Event::Unknown { .. } => {}
        }
        if events.send(GatewayEvent::Dispatch { seq, event }).is_err() {
            return Flow::Stop(Outcome::Shutdown);
        }
        if opened { Flow::Opened } else { Flow::Continue }
    }

    async fn flush(&mut self) -> Result<(), Outcome> {
        while !self.pending.is_empty() {
            let now = Instant::now();
            if self.limiter.delay(now).is_some() {
                return Ok(());
            }
            let Some(command) = self.pending.pop_front() else {
                return Ok(());
            };
            self.limiter.record(now);
            self.write(&command).await?;
        }
        Ok(())
    }

    async fn write(&mut self, command: &Command) -> Result<(), Outcome> {
        let json = match command.to_json() {
            Ok(json) => json,
            Err(error) => {
                warn!(%error, "could not serialize a gateway command");
                return Ok(());
            }
        };
        if let Some(tap) = &self.config.tap {
            tap.record(Traffic::GatewaySent(&json));
        }
        self.socket
            .send(WsMessage::Text(json.into()))
            .await
            .map_err(|error| {
                Outcome::Reconnect(Reconnect::resumable(
                    format!("send failed: {error}"),
                    self.healthy,
                ))
            })
    }
}

async fn next_attention(feed: &mut Option<AttentionFeed>) -> Reasons {
    match feed {
        Some(feed) => {
            feed.changed().await;
            feed.reasons()
        }
        None => std::future::pending().await,
    }
}

fn close_outcome(frame: Option<&CloseFrame>, healthy: bool) -> Outcome {
    let Some(frame) = frame else {
        return Outcome::Reconnect(Reconnect::resumable("closed without a code", healthy));
    };
    let code = u16::from(frame.code);
    let reason = if frame.reason.is_empty() {
        format!("closed with {code}")
    } else {
        format!("closed with {code}: {}", frame.reason)
    };
    match code {
        4004 | 4010..=4014 => Outcome::Fatal { code, reason },
        4007 | 4009 => Outcome::Reconnect(Reconnect {
            reason,
            resumable: false,
            healthy,
            invalid_session: false,
        }),
        _ => Outcome::Reconnect(Reconnect::resumable(reason, healthy)),
    }
}

#[cfg(test)]
mod tests;
