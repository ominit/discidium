use std::collections::VecDeque;
use std::sync::OnceLock;
use std::time::Duration;

use discidium_gateway::WeakGateway;
use discidium_model::{VoiceServer, VoiceState};
use discidium_voice::{Ask, Config, Frame, Heard, Purpose, Stats, Status, Voice, VoiceEvent};
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use super::*;
use crate::identity::random_uuid;

const VOICE_STATE: u8 = 4;
const ALLOW_RECORDING: u8 = 2;

pub trait CallAudio: Send + Sync {
    fn send_to(&self, frames: UnboundedSender<Frame>);
    fn hear(&self, heard: Heard);
    fn leave(&self, user: UserId);
}

#[derive(Clone, Debug, PartialEq)]
pub struct CallState {
    pub guild: Option<GuildId>,
    pub channel: ChannelId,
    pub status: Status,
    pub region: Option<Arc<str>>,
    pub stats: Option<Stats>,
    pub pings: Arc<VecDeque<(Instant, u32)>>,
    pub privacy_code: Option<String>,
    pub muted: bool,
    pub deafened: bool,
}

impl CallState {
    pub const HISTORY: Duration = Duration::from_mins(5);

    pub fn ping_ms(&self) -> Option<u32> {
        self.stats.map(|stats| stats.ping_ms)
    }

    fn reset_media(&mut self) {
        self.stats = None;
        self.pings = Arc::default();
        self.privacy_code = None;
    }

    fn record(&mut self, stats: Stats) -> bool {
        let changed = self.ping_ms() != Some(stats.ping_ms);
        self.stats = Some(stats);
        let pings = Arc::make_mut(&mut self.pings);
        while pings
            .front()
            .is_some_and(|(at, _)| stats.at.saturating_duration_since(*at) > Self::HISTORY)
        {
            pings.pop_front();
        }
        pings.push_back((stats.at, stats.ping_ms));
        changed
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallEnd {
    Disconnected,
    JoinedElsewhere,
    Failed,
}

pub(super) struct Call {
    state: CallState,
    audio: Arc<dyn CallAudio>,
    session: Option<String>,
    server: Option<(String, String)>,
    link: Option<Link>,
}

struct Link {
    voice: Voice,
    events: JoinHandle<()>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.events.abort();
    }
}

pub(super) struct Line {
    pub in_call: watch::Sender<bool>,
    pub gateway: OnceLock<WeakGateway>,
    pub runtime: Handle,
    pub transport: Transport,
    call: Mutex<Option<Call>>,
}

impl Line {
    pub fn new(runtime: Handle, transport: Transport) -> Self {
        Self {
            in_call: watch::Sender::new(false),
            gateway: OnceLock::new(),
            runtime,
            transport,
            call: Mutex::new(None),
        }
    }
}

pub(super) fn server_url(endpoint: &str) -> String {
    if endpoint.contains("://") {
        endpoint.to_owned()
    } else {
        format!("wss://{endpoint}/")
    }
}

impl Call {
    fn restart(&mut self) {
        self.link = None;
        self.state.status = Status::Connecting;
        self.state.region = None;
        self.state.reset_media();
    }
}

impl Shared {
    pub(super) fn with_call<T>(&self, act: impl FnOnce(&mut Option<Call>) -> T) -> T {
        let mut call = self
            .line
            .call
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        act(&mut call)
    }

    fn send_voice_state(&self, guild: Option<GuildId>, state: Option<&CallState>) {
        let mut wanted = json!({
            "guild_id": guild,
            "channel_id": state.map(|state| state.channel),
            "self_mute": state.is_some_and(|state| state.muted || state.deafened),
            "self_deaf": state.is_some_and(|state| state.deafened),
        });
        if self.kind == AccountKind::User
            && let Some(wanted) = wanted.as_object_mut()
        {
            let allows = self.cache().settings().allows_recording.unwrap_or(true);
            wanted.insert("self_video".to_owned(), json!(false));
            let flags = if allows { ALLOW_RECORDING } else { 0 };
            wanted.insert("flags".to_owned(), json!(flags));
        }
        self.send_raw(VOICE_STATE, wanted);
    }

    pub(super) fn send_raw(&self, op: u8, d: Value) {
        let mut outbound = Outbound::Gateway(Command::Raw { op, d });
        if let Err(error) = self.middleware.run(&mut outbound) {
            debug!(%error, op, "gateway command not sent");
            return;
        }
        if let (Outbound::Gateway(command), Some(gateway)) = (outbound, self.line.gateway.get())
            && let Err(error) = gateway.send(command)
        {
            debug!(%error, op, "gateway command not sent");
        }
    }

    pub(super) fn call_place(&self) -> Option<(Option<GuildId>, ChannelId, bool)> {
        self.with_call(|call| {
            let call = call.as_ref()?;
            let state = &call.state;
            Some((state.guild, state.channel, call.session.is_some()))
        })
    }

    pub(super) fn call_session(&self) -> Option<String> {
        self.with_call(|call| call.as_ref()?.session.clone())
    }

    pub(super) fn ask_call(&self, ask: Ask) {
        self.with_call(|call| {
            if let Some(link) = call.as_ref().and_then(|call| call.link.as_ref()) {
                link.voice.ask(ask);
            }
        });
    }

    fn end_call(&self, why: CallEnd) {
        if self.with_call(Option::take).is_some() {
            self.calls.forget_ring(None);
            self.line.in_call.send_replace(false);
            self.leave_stream();
            self.publish(&ClientEvent::CallEnded(why));
        }
    }

    fn voice_state(&self, state: &VoiceState) {
        let me = self.cache().me().map(|me| me.id);
        if me != Some(state.user_id) {
            return;
        }
        let current = self
            .gateway_session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let ours = state.session_id == current;
        let end = self.with_call(|call| {
            let call = call.as_mut()?;
            if !ours {
                return state.channel_id.map(|_| CallEnd::JoinedElsewhere);
            }
            let confirmed = call.session.is_some() || state.channel_id == Some(call.state.channel);
            if state.guild_id != call.state.guild || !confirmed {
                return None;
            }
            let Some(channel) = state.channel_id else {
                return Some(CallEnd::Disconnected);
            };
            if channel != call.state.channel {
                call.restart();
                call.server = None;
                call.state.channel = channel;
            }
            call.session.clone_from(&state.session_id);
            None
        });
        match end {
            Some(why) => self.end_call(why),
            None => self.publish(&ClientEvent::CallChanged),
        }
    }
}

pub(super) fn observe(shared: &Arc<Shared>, event: &Event) {
    if let Event::Ready(_) = event {
        let state = shared.with_call(|call| {
            let call = call.as_mut()?;
            call.restart();
            call.session = None;
            call.server = None;
            Some(call.state.clone())
        });
        if let Some(state) = state {
            shared.send_voice_state(state.guild, Some(&state));
            shared.publish(&ClientEvent::CallChanged);
        }
    } else if let Event::Resumed = event {
        catch_up(shared);
    } else if let Event::VoiceStateUpdate(state) = event {
        shared.voice_state(state);
        connect(shared);
    } else if let Event::VoiceServerUpdate(server) = event {
        voice_server(shared, server);
        connect(shared);
    }
}

fn catch_up(shared: &Shared) {
    let current = shared
        .gateway_session
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let known = current.and_then(|session| {
        shared
            .cache()
            .my_voice(&session)
            .map(|state| (state.guild_id, state.self_mute, state.self_deaf))
    });
    let call = shared.with_call(|call| {
        let call = call.as_ref()?;
        Some((call.state.clone(), call.session.is_some()))
    });
    match (call, known) {
        (Some((state, confirmed)), known) => {
            let wanted = (state.muted || state.deafened, state.deafened);
            if !confirmed || known.is_some_and(|(_, mute, deaf)| (mute, deaf) != wanted) {
                shared.send_voice_state(state.guild, Some(&state));
            }
        }
        (None, Some((guild, ..))) => shared.send_voice_state(guild, None),
        (None, None) => {}
    }
}

fn region(url: &str) -> Option<Arc<str>> {
    let url = url.parse::<wreq::Uri>().ok()?;
    let server = url.host()?.strip_suffix(".discord.media")?;
    let name = server
        .strip_prefix("c-")
        .unwrap_or(server)
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .trim_end_matches('-');
    (!name.is_empty() && name.chars().all(|c| c.is_ascii_alphabetic() || c == '-'))
        .then(|| Arc::from(name))
}

fn voice_server(shared: &Shared, server: &VoiceServer) {
    shared.with_call(|call| {
        let Some(call) = call else {
            return;
        };
        let ours = match (server.guild_id, server.channel_id) {
            (guild, Some(channel)) => channel == call.state.channel && guild == call.state.guild,
            (guild, None) => guild == call.state.guild,
        };
        if ours {
            call.restart();
            call.server = server
                .endpoint
                .as_deref()
                .map(|endpoint| (server_url(endpoint), server.token.clone()));
        }
    });
}

fn connect(shared: &Arc<Shared>) {
    let Some(user) = shared.cache().me().map(|me| me.id) else {
        return;
    };
    shared.with_call(|call| {
        let Some(call) = call else {
            return;
        };
        let (Some(session), Some((url, token)), None) = (&call.session, &call.server, &call.link)
        else {
            return;
        };
        let channel = call.state.channel;
        call.state.region = region(url);
        let config = Config {
            transport: shared.line.transport.clone(),
            url: url.clone(),
            server: call.state.guild.map_or(channel.get(), GuildId::get),
            channel,
            user,
            session: session.clone(),
            token: token.clone(),
            connection_id: random_uuid(),
            purpose: Purpose::Call,
            video: shared.theater.wants_video(),
        };
        let (voice, events) = Voice::connect(&shared.line.runtime, config);
        call.audio.send_to(voice.sender());
        voice.ask(shared.theater.cameras_shown());
        let relay = relay(Arc::downgrade(shared), Arc::clone(&call.audio), events);
        call.link = Some(Link {
            voice,
            events: shared.line.runtime.spawn(relay),
        });
    });
    shared.publish(&ClientEvent::CallChanged);
}

async fn relay(
    shared: std::sync::Weak<Shared>,
    audio: Arc<dyn CallAudio>,
    mut events: UnboundedReceiver<VoiceEvent>,
) {
    while let Some(event) = events.recv().await {
        let starting = matches!(
            event,
            VoiceEvent::Status(Status::Connecting | Status::Reconnecting)
        );
        let change: Box<dyn FnOnce(&mut CallState) + Send> = match event {
            VoiceEvent::Heard(heard) => {
                audio.hear(heard);
                continue;
            }
            VoiceEvent::Left(user) => {
                audio.leave(user);
                continue;
            }
            VoiceEvent::Seen(frame) => {
                if let Some(shared) = shared.upgrade() {
                    shared.theater.see(Feed::Camera(frame.user), frame);
                }
                continue;
            }
            VoiceEvent::Camera { user, camera } => {
                if let Some(shared) = shared.upgrade() {
                    shared.theater.note_camera(user, camera);
                    shared.publish(&ClientEvent::CallChanged);
                }
                continue;
            }
            VoiceEvent::Status(status) => Box::new(move |state| {
                state.status = status;
                if starting {
                    state.reset_media();
                }
            }),
            VoiceEvent::Stats(stats) => {
                let Some(shared) = shared.upgrade() else {
                    return;
                };
                if shared
                    .with_call(|call| call.as_mut().is_some_and(|call| call.state.record(stats)))
                {
                    shared.publish(&ClientEvent::CallChanged);
                }
                continue;
            }
            VoiceEvent::PrivacyCode(code) => Box::new(move |state| state.privacy_code = code),
            VoiceEvent::Lost { code, reason } => {
                tracing::warn!(?code, reason, "call lost");
                if let Some(shared) = shared.upgrade() {
                    let guild = shared.with_call(|call| call.as_ref()?.state.guild);
                    shared.send_voice_state(guild, None);
                    let runtime = shared.line.runtime.clone();
                    runtime.spawn(async move { shared.end_call(CallEnd::Failed) });
                }
                return;
            }
        };
        let Some(shared) = shared.upgrade() else {
            return;
        };
        if starting {
            shared.theater.forget_cameras();
        }
        let connected = shared.with_call(|call| {
            let state = &mut call.as_mut()?.state;
            change(state);
            Some(state.status == Status::Connected)
        });
        shared.line.in_call.send_if_modified(|in_call| {
            let now = connected == Some(true);
            std::mem::replace(in_call, now) != now
        });
        shared.publish(&ClientEvent::CallChanged);
    }
}

impl Session {
    pub fn join_call(
        &self,
        guild: Option<GuildId>,
        channel: ChannelId,
        muted: bool,
        deafened: bool,
        audio: Arc<dyn CallAudio>,
    ) {
        let state = CallState {
            guild,
            channel,
            status: Status::Connecting,
            region: None,
            stats: None,
            pings: Arc::default(),
            privacy_code: None,
            muted,
            deafened,
        };
        self.shared.calls.forget_ring(Some(channel));
        self.shared.with_call(|call| {
            *call = Some(Call {
                state: state.clone(),
                audio,
                session: None,
                server: None,
                link: None,
            });
        });
        self.shared.send_voice_state(guild, Some(&state));
        self.shared.publish(&ClientEvent::CallChanged);
    }

    pub fn call(&self) -> Option<CallState> {
        self.shared
            .with_call(|call| call.as_ref().map(|call| call.state.clone()))
    }

    pub fn silence_call(&self, muted: bool, deafened: bool) {
        let state = self.shared.with_call(|call| {
            let state = &mut call.as_mut()?.state;
            let changed = (state.muted, state.deafened) != (muted, deafened);
            state.muted = muted;
            state.deafened = deafened;
            changed.then(|| state.clone())
        });
        if let Some(state) = state {
            self.shared.send_voice_state(state.guild, Some(&state));
        }
    }

    pub fn leave_call(&self) {
        if let Some(state) = self.call() {
            self.shared.calls.forget_ring(None);
            self.shared.with_call(|call| *call = None);
            self.shared.line.in_call.send_replace(false);
            self.shared.leave_stream();
            self.shared.send_voice_state(state.guild, None);
            self.shared.publish(&ClientEvent::CallChanged);
        }
    }
}

#[cfg(test)]
pub(super) mod tests;
