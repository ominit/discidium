use std::time::Duration;

use discidium_model::{StreamCreate, StreamDelete, StreamEvent, StreamKey};
use discidium_voice::{Ask, Camera, Config, Encoded, Purpose, Status, Voice, VoiceEvent};
use serde_json::json;
use tokio::task::JoinHandle;

use super::voice::server_url;
use super::*;
use crate::identity::random_uuid;

const STOP: u8 = 19;
const WATCH: u8 = 20;
const ANSWER_WITHIN: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Feed {
    Camera(UserId),
    Stream(UserId),
}

pub trait CallVideo: Send + Sync {
    fn see(&self, feed: Feed, frame: Encoded);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Full,
    NotAllowed,
    ServerLimit,
    WrongPlace,
    NoAnswer,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamStage {
    Asking,
    Connecting,
    Live,
    Paused,
    Ended,
    Refused(Refusal),
    Lost,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamState {
    pub owner: UserId,
    pub channel: ChannelId,
    pub stage: StreamStage,
    pub viewers: usize,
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

struct Watching {
    turn: u64,
    key: StreamKey,
    audio: Arc<dyn CallAudio>,
    stage: StreamStage,
    paused: bool,
    viewers: usize,
    asked: bool,
    place: Option<(u64, ChannelId)>,
    server: Option<(String, String)>,
    link: Option<Link>,
}

impl Drop for Watching {
    fn drop(&mut self) {
        self.audio.leave(self.key.owner);
    }
}

#[derive(Default)]
struct Shown {
    cameras: BTreeMap<UserId, f64>,
    stream: Option<f64>,
}

#[derive(Default)]
pub(super) struct Theater {
    screens: Mutex<Option<Arc<dyn CallVideo>>>,
    watching: Mutex<Option<Watching>>,
    cameras: Mutex<BTreeMap<UserId, Camera>>,
    shown: Mutex<Shown>,
    turns: AtomicU64,
}

fn refusal(reason: Option<&str>) -> StreamStage {
    StreamStage::Refused(match reason {
        None | Some("user_requested" | "stream_ended") => return StreamStage::Ended,
        Some("stream_full") => Refusal::Full,
        Some("unauthorized") => Refusal::NotAllowed,
        Some("safety_guild_rate_limited") => Refusal::ServerLimit,
        Some("invalid_channel") => Refusal::WrongPlace,
        Some(_) => Refusal::Other,
    })
}

impl StreamStage {
    pub const fn is_over(self) -> bool {
        matches!(self, Self::Ended | Self::Refused(_) | Self::Lost)
    }
}

impl Watching {
    fn restart(&mut self) {
        self.link = None;
        self.server = None;
        self.place = None;
        self.asked = false;
        self.stage = StreamStage::Asking;
    }

    fn finish(&mut self, stage: StreamStage) {
        self.link = None;
        self.stage = stage;
    }

    fn state(&self) -> StreamState {
        let stage = if self.stage == StreamStage::Live && self.paused {
            StreamStage::Paused
        } else {
            self.stage
        };
        StreamState {
            owner: self.key.owner,
            channel: self.key.channel,
            stage,
            viewers: self.viewers,
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Theater {
    pub fn wants_video(&self) -> bool {
        lock(&self.screens).is_some()
    }

    pub fn see(&self, feed: Feed, frame: Encoded) {
        let screens = lock(&self.screens).clone();
        if let Some(screens) = screens {
            screens.see(feed, frame);
        }
    }

    pub fn note_camera(&self, user: UserId, camera: Camera) {
        lock(&self.cameras).insert(user, camera);
    }

    pub fn forget_cameras(&self) {
        lock(&self.cameras).clear();
    }

    pub fn cameras_shown(&self) -> Ask {
        Ask::Show(lock(&self.shown).cameras.clone())
    }

    fn stream_shown(&self, owner: UserId) -> Ask {
        let pixels = lock(&self.shown).stream;
        Ask::Show(pixels.into_iter().map(|pixels| (owner, pixels)).collect())
    }

    fn with<T>(&self, key: StreamKey, act: impl FnOnce(&mut Watching) -> T) -> Option<T> {
        lock(&self.watching)
            .as_mut()
            .filter(|watching| watching.key == key)
            .map(act)
    }
}

pub(super) fn observe(shared: &Arc<Shared>, event: &Event) {
    if let Event::Ready(_) = event {
        if let Some(watching) = lock(&shared.theater.watching).as_mut()
            && !watching.stage.is_over()
        {
            watching.restart();
        }
    } else if let Event::Stream(event) = event {
        heard(shared, event);
        connect(shared);
    }
    ask(shared);
}

fn heard(shared: &Arc<Shared>, event: &StreamEvent) {
    let known = shared.theater.with(event.key(), |watching| {
        if watching.stage.is_over() {
            return;
        }
        match event {
            StreamEvent::Create(StreamCreate {
                rtc_server_id,
                rtc_channel_id,
                viewer_ids,
                paused,
                ..
            }) => {
                let channel = rtc_channel_id.unwrap_or(watching.key.channel);
                watching.place = Some((rtc_server_id.get(), channel));
                watching.viewers = viewer_ids.len();
                watching.paused = *paused;
                watching.stage = StreamStage::Connecting;
            }
            StreamEvent::Server(server) => {
                watching.link = None;
                watching.stage = StreamStage::Connecting;
                watching.server = server
                    .endpoint
                    .as_deref()
                    .map(|endpoint| (server_url(endpoint), server.token.clone()));
            }
            StreamEvent::Update(update) => {
                watching.paused = update.paused.unwrap_or(watching.paused);
                if let Some(viewers) = &update.viewer_ids {
                    watching.viewers = viewers.len();
                }
            }
            StreamEvent::Delete(StreamDelete {
                unavailable: true, ..
            }) => {
                watching.link = None;
                watching.server = None;
                watching.stage = StreamStage::Connecting;
            }
            StreamEvent::Delete(delete) => watching.finish(refusal(delete.reason.as_deref())),
        }
    });
    if known.is_some() {
        shared.publish(&ClientEvent::CallChanged);
    }
}

fn ask(shared: &Arc<Shared>) {
    let place = shared.call_place();
    let mut watching = lock(&shared.theater.watching);
    let Some(current) = watching.as_mut() else {
        return;
    };
    let Some((guild, channel, joined)) = place else {
        *watching = None;
        return;
    };
    if (guild, channel) != (current.key.guild, current.key.channel) {
        *watching = None;
        drop(watching);
        shared.publish(&ClientEvent::CallChanged);
        return;
    }
    if !joined || current.asked || current.stage.is_over() {
        return;
    }
    current.asked = true;
    let (key, turn) = (current.key, current.turn);
    drop(watching);
    shared.send_raw(WATCH, json!({ "stream_key": key }));
    let waiting = Arc::downgrade(shared);
    shared.line.runtime.spawn(async move {
        tokio::time::sleep(ANSWER_WITHIN).await;
        let Some(shared) = waiting.upgrade() else {
            return;
        };
        let unanswered = shared.theater.with(key, |watching| {
            let unanswered = watching.turn == turn && watching.stage == StreamStage::Asking;
            if unanswered {
                watching.finish(StreamStage::Refused(Refusal::NoAnswer));
            }
            unanswered
        });
        if unanswered == Some(true) {
            shared.publish(&ClientEvent::CallChanged);
        }
    });
}

fn connect(shared: &Arc<Shared>) {
    let user = shared.cache().me().map(|me| me.id);
    let (Some(user), Some(session)) = (user, shared.call_session()) else {
        return;
    };
    if let Some(current) = lock(&shared.theater.watching).as_mut()
        && !current.stage.is_over()
    {
        current.connect(shared, user, session);
    }
}

impl Watching {
    fn connect(&mut self, shared: &Arc<Shared>, user: UserId, session: String) {
        let (Some((server, channel)), Some((url, token)), None) =
            (self.place, &self.server, &self.link)
        else {
            return;
        };
        let config = Config {
            transport: shared.line.transport.clone(),
            url: url.clone(),
            server,
            channel,
            user,
            session,
            token: token.clone(),
            connection_id: random_uuid(),
            purpose: Purpose::Stream,
            video: true,
        };
        let (voice, events) = Voice::connect(&shared.line.runtime, config);
        voice.ask(shared.theater.stream_shown(self.key.owner));
        let relay = relay(
            Arc::downgrade(shared),
            self.key,
            Arc::clone(&self.audio),
            events,
        );
        self.link = Some(Link {
            voice,
            events: shared.line.runtime.spawn(relay),
        });
    }
}

async fn relay(
    shared: std::sync::Weak<Shared>,
    key: StreamKey,
    audio: Arc<dyn CallAudio>,
    mut events: UnboundedReceiver<VoiceEvent>,
) {
    let owner = key.owner;
    while let Some(event) = events.recv().await {
        let Some(shared) = shared.upgrade() else {
            return;
        };
        let stage = match event {
            VoiceEvent::Seen(frame) => {
                if frame.user == owner {
                    shared.theater.see(Feed::Stream(owner), frame);
                }
                continue;
            }
            VoiceEvent::Heard(heard) => {
                if heard.user == owner {
                    audio.hear(heard);
                }
                continue;
            }
            VoiceEvent::Camera { .. }
            | VoiceEvent::Left(_)
            | VoiceEvent::Stats(_)
            | VoiceEvent::PrivacyCode(_) => continue,
            VoiceEvent::Status(Status::Connected) => StreamStage::Live,
            VoiceEvent::Status(_) => StreamStage::Connecting,
            VoiceEvent::Lost { code, reason } => {
                tracing::warn!(?code, reason, "stream lost");
                shared.send_raw(STOP, json!({ "stream_key": key }));
                let runtime = shared.line.runtime.clone();
                runtime.spawn(async move {
                    shared
                        .theater
                        .with(key, |watching| watching.finish(StreamStage::Lost));
                    shared.publish(&ClientEvent::CallChanged);
                });
                return;
            }
        };
        let changed = shared.theater.with(key, |watching| {
            std::mem::replace(&mut watching.stage, stage) != stage
        });
        if changed == Some(true) {
            shared.publish(&ClientEvent::CallChanged);
        }
    }
}

impl Shared {
    fn refresh_feed(&self, feed: Feed) {
        match feed {
            Feed::Camera(user) => self.ask_call(Ask::Keyframe(user)),
            Feed::Stream(owner) => {
                if let Some(current) = lock(&self.theater.watching).as_ref()
                    && let Some(link) = &current.link
                {
                    link.voice.ask(Ask::Keyframe(owner));
                }
            }
        }
    }

    pub(super) fn leave_stream(&self) {
        drop(lock(&self.theater.watching).take());
        self.theater.forget_cameras();
    }
}

impl Session {
    pub fn show_video_on(&self, screens: Arc<dyn CallVideo>) {
        if self.capabilities().video {
            *lock(&self.shared.theater.screens) = Some(screens);
        }
    }

    pub fn camera(&self, user: UserId) -> Option<Camera> {
        lock(&self.shared.theater.cameras).get(&user).copied()
    }

    pub fn stream(&self) -> Option<StreamState> {
        lock(&self.shared.theater.watching)
            .as_ref()
            .map(Watching::state)
    }

    pub fn watch_stream(&self, owner: UserId, audio: Arc<dyn CallAudio>) {
        let Some((guild, channel, _)) = self.shared.call_place() else {
            return;
        };
        if !self.capabilities().video {
            return;
        }
        self.end_stream();
        *lock(&self.shared.theater.watching) = Some(Watching {
            turn: self.shared.theater.turns.fetch_add(1, Ordering::Relaxed),
            key: StreamKey {
                guild,
                channel,
                owner,
            },
            audio,
            stage: StreamStage::Asking,
            paused: false,
            viewers: 0,
            asked: false,
            place: None,
            server: None,
            link: None,
        });
        ask(&self.shared);
        self.shared.publish(&ClientEvent::CallChanged);
    }

    pub fn stop_watching(&self) {
        if self.end_stream() {
            self.shared.publish(&ClientEvent::CallChanged);
        }
    }

    fn end_stream(&self) -> bool {
        let Some(watching) = lock(&self.shared.theater.watching).take() else {
            return false;
        };
        if watching.asked && !watching.stage.is_over() {
            let stop = json!({ "stream_key": watching.key });
            self.shared.send_raw(STOP, stop);
        }
        true
    }

    pub fn show_feeds(&self, feeds: &BTreeMap<Feed, f64>) {
        let mut cameras = BTreeMap::new();
        let mut stream = None;
        for (feed, pixels) in feeds {
            match feed {
                Feed::Camera(user) => {
                    cameras.insert(*user, *pixels);
                }
                Feed::Stream(_) => stream = Some(*pixels),
            }
        }
        let mut shown = lock(&self.shared.theater.shown);
        let cameras_changed = shown.cameras != cameras;
        let stream_changed = shown.stream != stream;
        *shown = Shown { cameras, stream };
        drop(shown);
        if cameras_changed {
            self.shared.ask_call(self.shared.theater.cameras_shown());
        }
        if stream_changed && let Some(current) = lock(&self.shared.theater.watching).as_ref() {
            let wanted = self.shared.theater.stream_shown(current.key.owner);
            if let Some(link) = &current.link {
                link.voice.ask(wanted);
            }
        }
    }

    pub fn feed_refresher(&self, feed: Feed) -> impl Fn() + Send + Sync + use<> {
        let shared = Arc::downgrade(&self.shared);
        move || {
            if let Some(shared) = shared.upgrade() {
                shared.refresh_feed(feed);
            }
        }
    }
}

#[cfg(test)]
mod tests;
