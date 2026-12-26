use std::collections::BTreeMap;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use discidium_model::UserId;
use discidium_net::WebSocket;
use futures_util::{SinkExt, StreamExt};
use tokio::net::UdpSocket;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::time::{sleep, sleep_until, timeout};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tracing::{debug, warn};

use crate::dave::{Dave, Reply};
use crate::peer::{Answer, Peer, Step};
use crate::signal::{self, Received, Signal};
use crate::video::{Layer, Packet, Tracks, Wants};
use crate::{Ask, Config, Encoded, Frame, Heard, Purpose, SILENCE, Status, VoiceEvent};

const HELLO_TIMEOUT: Duration = Duration::from_secs(20);
const LONGEST_HEARTBEAT: Duration = Duration::from_secs(5);
const MEDIA_WITHIN: Duration = Duration::from_secs(10);
const RESUME_WITHIN: Duration = Duration::from_mins(1);
const LINK_TRIES: u32 = 3;
const CALL_TRIES: u32 = 5;
const FIRST_WAIT: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(10);
const LARGEST_PACKET: usize = 2_000;
const FINAL: [u16; 4] = [4004, 4006, 4011, 4015];

type Connecting = Pin<Box<dyn Future<Output = Result<WebSocket, String>> + Send>>;

#[derive(Debug, thiserror::Error)]
enum End {
    #[error("{reason}")]
    Closed { code: Option<u16>, reason: String },
    #[error(transparent)]
    Peer(#[from] crate::peer::Error),
    #[error(transparent)]
    Dave(#[from] crate::dave::Error),
    #[error(transparent)]
    Socket(#[from] std::io::Error),
    #[error("the media connection was lost")]
    MediaLost,
    #[error("the media connection took too long")]
    MediaLate,
    #[error("nobody is listening")]
    Unwanted,
}

pub struct Inputs {
    pub frames: UnboundedReceiver<Frame>,
    pub asks: UnboundedReceiver<Ask>,
}

struct Media {
    socket: UdpSocket,
    local: SocketAddr,
}

struct Call<'a> {
    config: &'a Config,
    events: &'a UnboundedSender<VoiceEvent>,
    link: Option<WebSocket>,
    connecting: Option<Connecting>,
    failures: u32,
    resumable: bool,
    alive: Instant,
    sequence: Option<u16>,
    heartbeat: Duration,
    next_heartbeat: Option<Instant>,
    acked: bool,
    dave: Dave,
    peer: Peer,
    media: Option<Media>,
    media_due: Option<Instant>,
    connected: bool,
    announced: bool,
    privacy_code: Option<String>,
    tracks: Tracks,
    wants: Option<Wants>,
}

pub async fn run(config: Config, mut inputs: Inputs, events: UnboundedSender<VoiceEvent>) {
    let mut failures = 0;
    let mut shown = BTreeMap::new();
    loop {
        let mut call = Call::new(&config, &events);
        call.tracks.show(shown);
        let Err(end) = call.drive(&mut inputs).await;
        shown = call.tracks.take_shown();
        if call.connected {
            failures = 0;
        }
        hang_up(call.link.take()).await;
        if matches!(end, End::Unwanted) {
            return;
        }
        failures += 1;
        warn!(%end, failures, "voice connection ended");
        if failures > CALL_TRIES {
            let code = match &end {
                End::Closed { code, .. } => *code,
                End::Peer(_)
                | End::Dave(_)
                | End::Socket(_)
                | End::MediaLost
                | End::MediaLate
                | End::Unwanted => None,
            };
            let _ = events.send(VoiceEvent::Lost {
                code,
                reason: end.to_string(),
            });
            return;
        }
        if events
            .send(VoiceEvent::Status(Status::Reconnecting))
            .is_err()
        {
            return;
        }
        sleep(wait(failures)).await;
    }
}

fn wait(failures: u32) -> Duration {
    FIRST_WAIT
        .saturating_mul(1 << failures.min(8).saturating_sub(1))
        .min(LONGEST_WAIT)
        .mul_f64(fastrand::f64().mul_add(0.5, 0.75))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |now| u64::try_from(now.as_millis()).unwrap_or(u64::MAX))
}

fn connect(config: &Config, delay: Duration) -> Connecting {
    let transport = config.transport.clone();
    let url = format!("{}?v={}", config.url, signal::VERSION);
    Box::pin(async move {
        sleep(delay).await;
        match timeout(HELLO_TIMEOUT, transport.websocket(&url)).await {
            Ok(Ok(socket)) => Ok(socket),
            Ok(Err(error)) => Err(error.to_string()),
            Err(_elapsed) => Err("the voice server did not answer".to_owned()),
        }
    })
}

async fn opened(connecting: &mut Option<Connecting>) -> Result<WebSocket, String> {
    match connecting {
        Some(connecting) => connecting.await,
        None => std::future::pending().await,
    }
}

async fn next_message(
    link: &mut Option<WebSocket>,
) -> Option<Result<Message, tokio_tungstenite::tungstenite::Error>> {
    match link {
        Some(link) => link.next().await,
        None => std::future::pending().await,
    }
}

async fn next_packet(
    media: Option<&Media>,
    buffer: &mut [u8],
) -> std::io::Result<(usize, SocketAddr)> {
    match media {
        Some(media) => media.socket.recv_from(buffer).await,
        None => std::future::pending().await,
    }
}

async fn hang_up(link: Option<WebSocket>) {
    if let Some(mut link) = link {
        let _ = link
            .close(Some(CloseFrame {
                code: CloseCode::from(4000),
                reason: "".into(),
            }))
            .await;
    }
}

async fn at(instant: Option<Instant>) {
    match instant {
        Some(instant) => sleep_until(instant.into()).await,
        None => std::future::pending().await,
    }
}

async fn open_media(remote: SocketAddr) -> std::io::Result<Media> {
    let any: SocketAddr = if remote.is_ipv4() {
        (Ipv4Addr::UNSPECIFIED, 0).into()
    } else {
        (Ipv6Addr::UNSPECIFIED, 0).into()
    };
    let socket = UdpSocket::bind(any).await?;
    socket.connect(remote).await?;
    let local = socket.local_addr()?;
    Ok(Media { socket, local })
}

impl<'a> Call<'a> {
    fn new(config: &'a Config, events: &'a UnboundedSender<VoiceEvent>) -> Self {
        let now = Instant::now();
        Self {
            config,
            events,
            link: None,
            connecting: Some(connect(config, Duration::ZERO)),
            failures: 0,
            resumable: false,
            alive: now,
            sequence: None,
            heartbeat: LONGEST_HEARTBEAT,
            next_heartbeat: None,
            acked: true,
            dave: Dave::new(config.user, config.group()),
            peer: Peer::new(now),
            media: None,
            media_due: None,
            connected: false,
            announced: false,
            privacy_code: None,
            tracks: Tracks::default(),
            wants: None,
        }
    }

    fn tell(&self, event: VoiceEvent) -> Result<(), End> {
        self.events.send(event).map_err(|_closed| End::Unwanted)
    }

    async fn drive(&mut self, inputs: &mut Inputs) -> Result<std::convert::Infallible, End> {
        self.tell(VoiceEvent::Status(Status::Connecting))?;
        let mut buffer = vec![0; LARGEST_PACKET];
        loop {
            let wake = self.flush().await?;
            tokio::select! {
                opened = opened(&mut self.connecting) => {
                    self.connecting = None;
                    match opened {
                        Ok(link) => self.greet(link).await?,
                        Err(reason) => self.relink(None, reason)?,
                    }
                }
                message = next_message(&mut self.link) => self.receive(message).await?,
                () = at(self.next_heartbeat) => self.beat().await?,
                packet = next_packet(self.media.as_ref(), &mut buffer) => {
                    self.packet(packet, &buffer)?;
                }
                () = at(self.media_due) => return Err(End::MediaLate),
                () = at(wake) => self.peer.advance(Instant::now())?,
                frame = inputs.frames.recv() => match frame {
                    Some(frame) => self.speak(&frame).await?,
                    None => return Err(End::Unwanted),
                },
                ask = inputs.asks.recv() => match ask {
                    Some(ask) => self.obey(ask).await,
                    None => return Err(End::Unwanted),
                },
            }
        }
    }

    async fn flush(&mut self) -> Result<Option<Instant>, End> {
        loop {
            let watching = self.connected && self.dave.is_ready();
            if watching {
                for ssrc in self.tracks.keyframes_wanted(Instant::now()) {
                    self.peer.ask_keyframe(ssrc);
                }
            }
            match self.peer.poll()? {
                Step::Wait(at) => {
                    let due = self.tracks.due().filter(|_| watching);
                    let wake = due.map_or(at, |due| due.min(at));
                    return Ok(self.media.is_some().then_some(wake));
                }
                Step::Send(packet) => {
                    if let Some(media) = &self.media
                        && let Err(error) = media.socket.send(&packet).await
                    {
                        debug!(%error, "voice packet not sent");
                    }
                }
                Step::Connected => {
                    self.connected = true;
                    self.media_due = None;
                    self.failures = 0;
                    self.introduce().await;
                    self.tell(VoiceEvent::Status(Status::Connected))?;
                }
                Step::Disconnected => return Err(End::MediaLost),
                Step::Heard(heard) => self.hear(heard)?,
                Step::Video { ssrc, packet } => self.see(ssrc, packet)?,
            }
        }
    }

    fn hear(&mut self, mut heard: Heard) -> Result<(), End> {
        if heard.opus != SILENCE {
            let Some(opus) = self.dave.decrypt(heard.user, &heard.opus) else {
                return Ok(());
            };
            heard.opus = opus;
        }
        self.tell(VoiceEvent::Heard(heard))
    }

    fn see(&mut self, ssrc: u32, packet: Packet) -> Result<(), End> {
        for (user, whole) in self.tracks.receive(Instant::now(), ssrc, packet) {
            let ready = self.dave.is_ready();
            let data = ready.then(|| self.dave.decrypt_video(user, &whole.data));
            let Some(data) = data.flatten() else {
                self.tracks.restart(user);
                continue;
            };
            self.tell(VoiceEvent::Seen(Encoded {
                user,
                codec: whole.codec,
                turn: whole.turn,
                keyframe: whole.keyframe,
                data,
            }))?;
        }
        Ok(())
    }

    fn packet(
        &mut self,
        packet: std::io::Result<(usize, SocketAddr)>,
        buffer: &[u8],
    ) -> Result<(), End> {
        let (Ok((length, source)), Some(media)) = (packet, &self.media) else {
            return Ok(());
        };
        let bytes = buffer.get(..length).unwrap_or_default();
        if let Err(error) = self
            .peer
            .receive(Instant::now(), source, media.local, bytes)
        {
            debug!(%error, "voice packet ignored");
        }
        Ok(())
    }

    async fn speak(&mut self, frame: &Frame) -> Result<(), End> {
        if !self.connected {
            return Ok(());
        }
        let Some(payload) = self.dave.encrypt(&frame.opus) else {
            return Ok(());
        };
        if !self.announced {
            self.announced = true;
            self.write(signal::speaking(self.peer.ssrc(), true)).await;
        }
        self.peer.send(Instant::now(), frame, payload);
        Ok(())
    }

    async fn greet(&mut self, link: WebSocket) -> Result<(), End> {
        self.link = Some(link);
        self.acked = true;
        self.next_heartbeat = None;
        if self.resumable {
            if self.alive.elapsed() > RESUME_WITHIN {
                return Err(End::Closed {
                    code: None,
                    reason: "away for too long to resume".to_owned(),
                });
            }
            self.write(signal::resume(self.config, self.sequence)).await;
        } else {
            self.write(signal::identify(self.config)).await;
            self.tell(VoiceEvent::Status(Status::Authenticating))?;
        }
        Ok(())
    }

    fn relink(&mut self, code: Option<u16>, reason: String) -> Result<(), End> {
        self.link = None;
        self.next_heartbeat = None;
        self.failures += 1;
        let hopeless = code.is_some_and(|code| FINAL.contains(&code));
        if hopeless || self.failures > LINK_TRIES {
            return Err(End::Closed { code, reason });
        }
        debug!(?code, reason, "voice gateway disconnected");
        self.connecting = Some(connect(self.config, wait(self.failures)));
        Ok(())
    }

    async fn write(&mut self, text: String) {
        self.transmit(Message::text(text)).await;
    }

    async fn transmit(&mut self, message: Message) {
        if let Some(link) = &mut self.link
            && let Err(error) = link.send(message).await
        {
            debug!(%error, "voice message not sent");
        }
    }

    async fn answer(&mut self, replies: impl IntoIterator<Item = Reply>) {
        for reply in replies {
            self.transmit(match reply {
                Reply::Text(text) => Message::text(text),
                Reply::Binary(bytes) => Message::binary(bytes),
            })
            .await;
        }
    }

    async fn introduce(&mut self) {
        let ssrc = self.peer.ssrc();
        if self.config.purpose == Purpose::Stream {
            self.write(signal::speaking(ssrc, false)).await;
        }
        if self.config.video {
            self.write(signal::no_camera(ssrc)).await;
        }
        self.wants = None;
        self.update_wants().await;
    }

    async fn obey(&mut self, ask: Ask) {
        match ask {
            Ask::Show(shown) => {
                self.tracks.show(shown);
                self.update_wants().await;
            }
            Ask::Keyframe(user) => self.tracks.restart(user),
        }
    }

    async fn watch(&mut self, user: UserId, layers: Vec<Layer>) -> Result<(), End> {
        let before = self.tracks.camera(user);
        for layer in &layers {
            self.peer.watch(*layer);
        }
        for gone in self.tracks.update(user, layers) {
            self.peer.unwatch(gone.ssrc);
        }
        self.update_wants().await;
        let camera = self.tracks.camera(user);
        if camera != before {
            self.tell(VoiceEvent::Camera { user, camera })?;
        }
        Ok(())
    }

    async fn update_wants(&mut self) {
        let wants = self.tracks.wants();
        let before = self.wants.as_ref();
        let nothing_to_say = before.is_none() && wants == Wants::default();
        if !self.connected || nothing_to_say || before == Some(&wants) {
            return;
        }
        self.write(signal::wants(&wants)).await;
        self.wants = Some(wants);
    }

    async fn beat(&mut self) -> Result<(), End> {
        if !self.acked {
            return self.relink(None, "the voice server stopped answering".to_owned());
        }
        self.acked = false;
        self.next_heartbeat = Some(Instant::now() + self.heartbeat);
        self.write(signal::heartbeat(now_ms(), self.sequence)).await;
        Ok(())
    }

    async fn receive(
        &mut self,
        message: Option<Result<Message, tokio_tungstenite::tungstenite::Error>>,
    ) -> Result<(), End> {
        let received = match message {
            Some(Ok(Message::Text(text))) => signal::parse_text(&text),
            Some(Ok(Message::Binary(bytes))) => signal::parse_binary(&bytes),
            Some(Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_))) => return Ok(()),
            Some(Ok(Message::Close(frame))) => {
                let (code, reason) = frame.map_or((None, String::new()), |frame| {
                    (Some(u16::from(frame.code)), frame.reason.to_string())
                });
                return self.relink(code, reason);
            }
            Some(Err(error)) => return self.relink(None, error.to_string()),
            None => return self.relink(None, "the voice server hung up".to_owned()),
        };
        match received {
            Ok(Received { sequence, signal }) => {
                self.sequence = sequence.or(self.sequence);
                self.handle(signal).await
            }
            Err(error) => {
                warn!(%error, "voice message ignored");
                Ok(())
            }
        }
    }

    async fn handle(&mut self, signal: Signal) -> Result<(), End> {
        match signal {
            Signal::Hello { interval_ms } => {
                self.heartbeat = Duration::from_millis(interval_ms).min(LONGEST_HEARTBEAT);
                self.next_heartbeat = Some(Instant::now() + self.heartbeat);
            }
            Signal::Ready { ssrc: _ } => {
                self.write(signal::backend_version()).await;
                let offer = self.peer.offer();
                self.write(signal::select_webrtc(&offer, &self.config.connection_id))
                    .await;
                self.tell(VoiceEvent::Status(Status::OpeningMedia))?;
            }
            Signal::Session(session) => {
                self.resumable = true;
                let answer = Answer::parse(&session.sdp)?;
                let media = open_media(answer.address()).await?;
                self.peer.accept(answer, media.local)?;
                self.media = Some(media);
                self.media_due = Some(Instant::now() + MEDIA_WITHIN);
                let package = self.dave.start(session.dave_protocol_version)?;
                self.answer([package]).await;
            }
            Signal::HeartbeatRequest => {
                self.write(signal::heartbeat(now_ms(), self.sequence)).await;
            }
            Signal::HeartbeatAck { sent_ms } => {
                self.acked = true;
                self.alive = Instant::now();
                let ping = now_ms().saturating_sub(sent_ms);
                self.tell(VoiceEvent::Ping(u32::try_from(ping).unwrap_or(u32::MAX)))?;
            }
            Signal::Resumed => self.failures = 0,
            Signal::Speaking { user, ssrc, on } => {
                if on && user != self.config.user {
                    self.peer.listen(user, ssrc);
                }
            }
            Signal::Video {
                user,
                audio,
                layers,
            } => {
                if user != self.config.user {
                    self.peer.listen(user, audio);
                    self.watch(user, layers).await?;
                }
            }
            Signal::Joined(users) => {
                for user in users {
                    self.dave.join(user);
                }
            }
            Signal::Left(user) => {
                self.dave.leave(user);
                self.peer.forget(user);
                self.watch(user, Vec::new()).await?;
                self.tell(VoiceEvent::Left(user))?;
            }
            Signal::PrepareTransition { id, version } => {
                let reply = self.dave.prepare(id, version)?;
                self.answer(reply).await;
            }
            Signal::ExecuteTransition { id } => self.dave.execute(id)?,
            Signal::PrepareEpoch { epoch, version } => {
                if epoch == 1 {
                    let package = self.dave.start(version)?;
                    self.answer([package]).await;
                }
            }
            Signal::ExternalSender(sender) => self.dave.external_sender(&sender)?,
            Signal::Proposals(proposals) => {
                let reply = self.dave.proposals(&proposals)?;
                self.answer(reply).await;
            }
            Signal::Commit {
                transition,
                message,
            } => {
                let replies = self.dave.commit(transition, &message)?;
                self.answer(replies).await;
                self.report_code()?;
            }
            Signal::Welcome {
                transition,
                message,
            } => {
                let replies = self.dave.welcome(transition, &message)?;
                self.answer(replies).await;
                self.report_code()?;
            }
            Signal::Other(op) => debug!(op, "unhandled voice message"),
        }
        Ok(())
    }

    fn report_code(&mut self) -> Result<(), End> {
        let code = self.dave.privacy_code();
        if code != self.privacy_code {
            self.privacy_code.clone_from(&code);
            self.tell(VoiceEvent::PrivacyCode(code))?;
        }
        Ok(())
    }
}
