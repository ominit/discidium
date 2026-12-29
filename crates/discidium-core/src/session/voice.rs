use std::collections::VecDeque;
use std::sync::OnceLock;
use std::time::Duration;

use discidium_gateway::WeakGateway;
use discidium_model::{VoiceServer, VoiceState};
use discidium_voice::{Ask, Config, Frame, Heard, Purpose, Stats, Status, Voice, VoiceEvent};
use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::task::{self, JoinHandle};

use super::*;
use crate::identity::random_uuid;

mod publish;

const VOICE_STATE: u8 = 4;
const ALLOW_RECORDING: u8 = 2;
const JOIN_WITHIN: Duration = Duration::from_secs(15);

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
    deadline: Option<JoinDeadline>,
    link: Option<Link>,
    camera: bool,
    pub(super) broadcast: Option<stream::Stream>,
}

struct JoinDeadline(JoinHandle<()>);

impl JoinDeadline {
    fn new(shared: &Arc<Shared>, within: Duration) -> Self {
        let waiting = Arc::downgrade(shared);
        let deadline = tokio::time::Instant::now() + within;
        Self(shared.line.runtime.spawn(async move {
            tokio::time::sleep_until(deadline).await;
            if let Some(shared) = waiting.upgrade() {
                shared.join_timed_out(task::id());
            }
        }))
    }
}

impl Drop for JoinDeadline {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub(super) struct Link {
    pub(super) voice: Voice,
    pub(super) events: JoinHandle<()>,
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
    fn current_relay(&self, id: task::Id) -> bool {
        self.link
            .as_ref()
            .is_some_and(|link| link.events.id() == id)
    }

    fn restart(&mut self, shared: &Arc<Shared>) {
        self.link = None;
        self.deadline = Some(JoinDeadline::new(shared, JOIN_WITHIN));
        self.state.status = Status::Connecting;
        self.state.region = None;
        self.state.reset_media();
        shared.line.in_call.send_replace(false);
        shared.theater.forget_cameras();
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

    fn send_voice_state(
        &self,
        guild: Option<GuildId>,
        state: Option<&CallState>,
        camera: bool,
    ) -> bool {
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
            wanted.insert("self_video".to_owned(), json!(camera));
            let flags = if allows { ALLOW_RECORDING } else { 0 };
            wanted.insert("flags".to_owned(), json!(flags));
        }
        let Some(command) = self.prepare_raw(VOICE_STATE, wanted) else {
            return false;
        };
        self.with_call(|call| {
            let current = match (call, state) {
                (None, None) => true,
                (Some(call), Some(state)) => {
                    call.state.guild == state.guild
                        && call.state.channel == state.channel
                        && call.state.muted == state.muted
                        && call.state.deafened == state.deafened
                        && call.camera == camera
                }
                _ => false,
            };
            current && self.enqueue(VOICE_STATE, command)
        })
    }

    pub(super) fn send_raw(&self, op: u8, d: Value) -> bool {
        self.prepare_raw(op, d)
            .is_some_and(|command| self.enqueue(op, command))
    }

    fn prepare_raw(&self, op: u8, d: Value) -> Option<Command> {
        let mut outbound = Outbound::Gateway(Command::Raw { op, d });
        if let Err(error) = self.middleware.run(&mut outbound) {
            debug!(%error, op, "gateway command not sent");
            return None;
        }
        let Outbound::Gateway(command) = outbound else {
            return None;
        };
        Some(command)
    }

    fn enqueue(&self, op: u8, command: Command) -> bool {
        let Some(gateway) = self.line.gateway.get() else {
            return false;
        };
        if let Err(error) = gateway.send(command) {
            debug!(%error, op, "gateway command not sent");
            return false;
        }
        true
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

    fn join_timed_out(&self, id: task::Id) {
        self.end_call(Some(CallEnd::Failed), |call| {
            if call
                .deadline
                .as_ref()
                .is_none_or(|deadline| deadline.0.id() != id)
            {
                return false;
            }
            tracing::warn!(
                waiting_for_voice_state = call.session.is_none(),
                waiting_for_voice_server = call.server.is_none(),
                "timed out joining voice on the gateway"
            );
            true
        });
    }

    fn end_call(&self, why: Option<CallEnd>, current: impl FnOnce(&Call) -> bool) {
        let ended = self.with_call(|slot| {
            let call = slot.take_if(|call| current(call))?;
            self.calls.forget_ring(None);
            self.line.in_call.send_replace(false);
            self.leave_stream();
            Some(call)
        });
        let Some(mut call) = ended else {
            return;
        };
        if matches!(why, None | Some(CallEnd::Failed)) {
            self.end_broadcast(call.broadcast.take());
            self.send_voice_state(call.state.guild, None, false);
        }
        self.with_call(|current| {
            if current.is_some() {
                return;
            }
            self.publish(&why.map_or(ClientEvent::CallChanged, ClientEvent::CallEnded));
            if why == Some(CallEnd::Failed) && call.deadline.is_some() {
                let error = if call.session.is_none() {
                    "Discord didn't confirm the join in time. Try again."
                } else {
                    "Discord didn't assign a voice server in time. Try joining again."
                };
                self.publish(&ClientEvent::RequestFailed {
                    action: "join the call".to_owned(),
                    error: error.to_owned(),
                });
            }
        });
    }

    fn voice_state(self: &Arc<Self>, state: &VoiceState) {
        let me = self.cache().me().map(|me| me.id);
        if me != Some(state.user_id) {
            return;
        }
        let current = self
            .gateway_session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if state.session_id != current {
            if state.channel_id.is_some() {
                self.end_call(Some(CallEnd::JoinedElsewhere), |_| true);
            }
            return;
        }
        let Some(channel) = state.channel_id else {
            self.end_call(Some(CallEnd::Disconnected), |call| {
                state.guild_id == call.state.guild && call.session.is_some()
            });
            return;
        };
        let moved = self.with_call(|call| {
            let call = call.as_mut()?;
            if state.guild_id != call.state.guild
                || (call.session.is_none() && channel != call.state.channel)
            {
                return None;
            }
            call.session.clone_from(&state.session_id);
            if channel == call.state.channel {
                return None;
            }
            call.restart(self);
            call.server = None;
            call.state.channel = channel;
            Some(call.take_publication())
        });
        if let Some(publication) = moved {
            self.withdraw(publication);
        }
        self.publish(&ClientEvent::CallChanged);
    }
}

pub(super) fn observe(shared: &Arc<Shared>, event: &Event) {
    if let Event::Ready(_) = event {
        let state = shared.with_call(|call| {
            let call = call.as_mut()?;
            call.restart(shared);
            call.take_publication();
            call.session = None;
            call.server = None;
            Some(call.state.clone())
        });
        if let Some(state) = state {
            shared.send_voice_state(state.guild, Some(&state), false);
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
    shared.check_publication(event);
}

fn catch_up(shared: &Shared) {
    let current = shared
        .gateway_session
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let known = current.and_then(|session| {
        shared.cache().my_voice(&session).map(|state| {
            (
                state.guild_id,
                state.self_mute,
                state.self_deaf,
                state.self_video,
            )
        })
    });
    let call = shared.with_call(|call| {
        let call = call.as_ref()?;
        Some((call.state.clone(), call.session.is_some(), call.camera))
    });
    match (call, known) {
        (Some((state, confirmed, camera)), known) => {
            let wanted = (state.muted || state.deafened, state.deafened, camera);
            if !confirmed
                || known.is_some_and(|(_, mute, deaf, video)| (mute, deaf, video) != wanted)
            {
                shared.send_voice_state(state.guild, Some(&state), camera);
            }
        }
        (None, Some((guild, ..))) => {
            shared.send_voice_state(guild, None, false);
        }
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

fn voice_server(shared: &Arc<Shared>, server: &VoiceServer) {
    shared.with_call(|call| {
        let Some(call) = call else {
            return;
        };
        let ours = match (server.guild_id, server.channel_id) {
            (guild, Some(channel)) => channel == call.state.channel && guild == call.state.guild,
            (guild, None) => guild == call.state.guild,
        };
        if ours {
            if call.link.is_some() {
                call.restart(shared);
            }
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
            video: shared.kind.capabilities().video,
        };
        let (voice, events) = Voice::connect(&shared.line.runtime, config);
        call.audio.send_to(voice.sender());
        voice.ask(shared.theater.cameras_shown());
        call.deadline = None;
        let relay = relay(Arc::downgrade(shared), events);
        call.link = Some(Link {
            voice,
            events: shared.line.runtime.spawn(relay),
        });
    });
    shared.publish(&ClientEvent::CallChanged);
}

async fn relay(shared: std::sync::Weak<Shared>, mut events: UnboundedReceiver<VoiceEvent>) {
    let id = task::id();
    while let Some(event) = events.recv().await {
        let Some(shared) = shared.upgrade() else {
            return;
        };
        shared.voice_event(id, event);
    }
}

impl Shared {
    fn with_relay<T>(&self, id: task::Id, act: impl FnOnce(&mut Call) -> T) -> Option<T> {
        self.with_call(|call| call.as_mut().filter(|call| call.current_relay(id)).map(act))
    }

    fn voice_event(&self, id: task::Id, event: VoiceEvent) {
        let changed = match event {
            VoiceEvent::Heard(heard) => {
                if let Some(audio) = self.with_relay(id, |call| Arc::clone(&call.audio)) {
                    audio.hear(heard);
                }
                return;
            }
            VoiceEvent::Left(user) => {
                if let Some(audio) = self.with_relay(id, |call| Arc::clone(&call.audio)) {
                    audio.leave(user);
                }
                return;
            }
            VoiceEvent::Seen(frame) => {
                if self.with_relay(id, |_| ()).is_some() {
                    self.theater.see(Feed::Camera(frame.user), frame);
                }
                return;
            }
            VoiceEvent::Camera { user, camera } => self
                .with_relay(id, |_| self.theater.note_camera(user, camera))
                .is_some(),
            VoiceEvent::Status(status) => {
                let Some(publication) = self.with_relay(id, |call| {
                    call.state.status = status;
                    let connected = status == Status::Connected;
                    self.line.in_call.send_if_modified(|in_call| {
                        std::mem::replace(in_call, connected) != connected
                    });
                    matches!(status, Status::Connecting | Status::Reconnecting).then(|| {
                        call.state.reset_media();
                        self.theater.forget_cameras();
                        call.take_publication()
                    })
                }) else {
                    return;
                };
                if let Some(publication) = publication {
                    self.withdraw(publication);
                }
                true
            }
            VoiceEvent::Stats(stats) => self
                .with_relay(id, |call| call.state.record(stats))
                .unwrap_or(false),
            VoiceEvent::PrivacyCode(code) => self
                .with_relay(id, |call| call.state.privacy_code = code)
                .is_some(),
            VoiceEvent::Lost { code, reason } => {
                self.end_call(Some(CallEnd::Failed), |call| {
                    if !call.current_relay(id) {
                        return false;
                    }
                    tracing::warn!(?code, reason, "call lost");
                    true
                });
                return;
            }
        };
        if changed {
            self.publish(&ClientEvent::CallChanged);
        }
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
        let previous = self.shared.with_call(|call| {
            self.shared.calls.forget_ring(Some(channel));
            if call.is_some() {
                self.shared.leave_stream();
                self.shared.line.in_call.send_replace(false);
            }
            call.replace(Call {
                state: state.clone(),
                audio,
                session: None,
                server: None,
                deadline: Some(JoinDeadline::new(&self.shared, JOIN_WITHIN)),
                link: None,
                camera: false,
                broadcast: None,
            })
        });
        if let Some(mut previous) = previous {
            self.shared.end_broadcast(previous.broadcast.take());
        }
        self.shared.send_voice_state(guild, Some(&state), false);
        self.shared.publish(&ClientEvent::CallChanged);
    }

    pub fn call(&self) -> Option<CallState> {
        self.shared
            .with_call(|call| call.as_ref().map(|call| call.state.clone()))
    }

    pub fn silence_call(&self, muted: bool, deafened: bool) {
        let state = self.shared.with_call(|call| {
            let call = call.as_mut()?;
            let state = &mut call.state;
            let changed = (state.muted, state.deafened) != (muted, deafened);
            state.muted = muted;
            state.deafened = deafened;
            changed.then(|| (state.clone(), call.camera))
        });
        if let Some((state, camera)) = state {
            self.shared
                .send_voice_state(state.guild, Some(&state), camera);
        }
    }

    pub fn leave_call(&self) {
        self.shared.end_call(None, |_| true);
    }
}

#[cfg(test)]
pub(super) mod tests;
