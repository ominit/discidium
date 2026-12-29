pub mod card;
pub mod h264;
mod robot;
mod trouble;

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use axum::routing::get;
use futures_util::{SinkExt, StreamExt};
use openmls::prelude::tls_codec::{DeserializeBytes, Serialize, VLBytes};
use openmls::prelude::{
    BasicCredential, Ciphersuite, ExternalProposal, ExternalSender, GroupEpoch, GroupId,
    KeyPackage, KeyPackageIn, LeafNodeIndex, MlsMessageIn, MlsMessageOut, OpenMlsProvider,
    ProtocolVersion, SenderExtensionIndex,
};
use openmls_basic_credential::SignatureKeyPair;
use openmls_rust_crypto::OpenMlsRustCrypto;
use serde_json::{Value, json};
use str0m::config::Fingerprint;
use str0m::media::{MediaKind, Mid, Pt};
use str0m::net::{Protocol, Receive};
use str0m::rtp::{Extension, ExtensionMap, RtpPacket, RtpWrite};
use str0m::unversioned::{H264Packetizer, Packetizer, Vp8Packetizer};
use str0m::{Candidate, Event, IceCreds, Input, Output, Rtc};
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::JoinHandle;
use tracing::warn;

pub use self::robot::FakeCamera;
use self::robot::{Order, Outgoing, Robot};
use self::trouble::Line;
pub use self::trouble::Trouble;

const SUITE: Ciphersuite = Ciphersuite::MLS_128_DHKEMP256_AES128GCM_SHA256_P256;
const TICK: Duration = Duration::from_millis(5);
const LARGEST_PACKET: usize = 2_000;
const VIDEO_PAYLOAD: usize = 1_100;
const OPUS: u8 = 111;
const VP8: u8 = 96;
const VP8_RTX: u8 = 97;
const H264: u8 = 102;
const H264_RTX: u8 = 103;
const BASELINE: u32 = 0x42_E0_1F;
const QUARTER_SSRC: u32 = 1 << 30;

type ClientId = u64;
type Problem = Box<dyn std::error::Error + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoCodec {
    H264,
    Vp8,
}

enum Incoming {
    Opened(UnboundedSender<Message>),
    Text(Value),
    Binary(Vec<u8>),
    Packet(SocketAddr, Vec<u8>),
    Hired {
        messages: UnboundedSender<Message>,
        orders: UnboundedSender<Order>,
        user: u64,
        group: u64,
    },
    Camera(Option<bool>),
    Video(Outgoing),
    Sound(Vec<u8>),
    Trouble(Trouble),
    Closed,
}

type Mailbox = UnboundedSender<(ClientId, Incoming)>;

#[derive(Default)]
struct Notes {
    wants: BTreeMap<u64, Value>,
    videos: BTreeMap<u64, Value>,
    frames: BTreeMap<u64, usize>,
    keyframes: u64,
}

pub struct FakeVoice {
    addr: SocketAddr,
    mailbox: Mailbox,
    notes: Arc<Mutex<Notes>>,
    tasks: [JoinHandle<()>; 2],
}

impl Drop for FakeVoice {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

impl FakeVoice {
    pub async fn start() -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let (mailbox, incoming) = unbounded_channel();
        let notes = Arc::<Mutex<Notes>>::default();
        let room = Room::new(mailbox.clone(), Arc::clone(&notes)).map_err(std::io::Error::other)?;
        let router = Router::new()
            .route("/call/", get(open))
            .with_state(mailbox.clone());
        let serve = tokio::spawn(async move {
            if let Err(error) = axum::serve(listener, router).await {
                warn!(%error, "fake voice server stopped");
            }
        });
        Ok(Self {
            addr,
            mailbox,
            notes,
            tasks: [serve, tokio::spawn(room.run(incoming))],
        })
    }

    pub fn url(&self) -> String {
        format!("ws://{}/call/", self.addr)
    }

    pub fn camera(&self, user: u64, group: u64) -> FakeCamera {
        let id = fastrand::u64(..);
        let (messages, received) = unbounded_channel();
        let (orders, ordered) = unbounded_channel();
        let _ = self.mailbox.send((
            id,
            Incoming::Hired {
                messages,
                orders: orders.clone(),
                user,
                group,
            },
        ));
        let robot = Robot {
            id,
            user,
            group,
            mailbox: self.mailbox.clone(),
        };
        tokio::spawn(robot.run(received, ordered));
        FakeCamera { orders }
    }

    pub fn trouble(&self, trouble: Trouble) {
        let _ = self.mailbox.send((0, Incoming::Trouble(trouble)));
    }

    fn notes(&self) -> std::sync::MutexGuard<'_, Notes> {
        self.notes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn wants(&self, user: u64) -> Value {
        self.notes().wants.get(&user).cloned().unwrap_or_default()
    }

    pub fn video_frames(&self, user: u64) -> usize {
        self.notes().frames.get(&user).copied().unwrap_or_default()
    }

    pub fn video_state(&self, user: u64) -> Value {
        self.notes().videos.get(&user).cloned().unwrap_or_default()
    }

    pub fn keyframe_requests(&self) -> u64 {
        self.notes().keyframes
    }
}

async fn open(State(mailbox): State<Mailbox>, upgrade: WebSocketUpgrade) -> Response {
    upgrade.on_upgrade(move |socket| relay(socket, mailbox))
}

async fn relay(socket: WebSocket, mailbox: Mailbox) {
    let client = fastrand::u64(..);
    let (mut sink, mut stream) = socket.split();
    let (sender, mut outgoing) = unbounded_channel();
    let tell = |incoming| mailbox.send((client, incoming)).is_ok();
    tell(Incoming::Opened(sender));
    loop {
        tokio::select! {
            message = outgoing.recv() => {
                let Some(message) = message else { break };
                if sink.send(message).await.is_err() {
                    break;
                }
            }
            message = stream.next() => {
                let incoming = match message {
                    Some(Ok(Message::Text(text))) => {
                        Incoming::Text(serde_json::from_str(&text).unwrap_or_default())
                    }
                    Some(Ok(Message::Binary(bytes))) => Incoming::Binary(bytes.to_vec()),
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                };
                if !tell(incoming) {
                    break;
                }
            }
        }
    }
    tell(Incoming::Closed);
}

struct Media {
    rtc: Rtc,
    socket: Arc<UdpSocket>,
    local: SocketAddr,
    reader: JoinHandle<()>,
}

impl Drop for Media {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

struct Client {
    sender: UnboundedSender<Message>,
    orders: Option<UnboundedSender<Order>>,
    camera: Option<bool>,
    sent: BTreeMap<u32, u64>,
    sequence: u16,
    user: u64,
    group: u64,
    ssrc: Option<u32>,
    assigned: u32,
    wants: Value,
    media: Option<Media>,
}

impl Client {
    const fn new(sender: UnboundedSender<Message>) -> Self {
        Self {
            sender,
            orders: None,
            camera: None,
            sent: BTreeMap::new(),
            sequence: 0,
            user: 0,
            group: 0,
            ssrc: None,
            assigned: 0,
            wants: Value::Null,
            media: None,
        }
    }

    fn video_ssrc(&self) -> Option<u32> {
        self.orders.as_ref()?;
        Some(self.ssrc? + 1)
    }

    fn next(&mut self, ssrc: u32) -> u64 {
        let sent = self.sent.entry(ssrc).or_insert(1);
        *sent += 1;
        *sent
    }

    fn wants(&self, ssrc: u32) -> bool {
        self.wants
            .get(ssrc.to_string())
            .or_else(|| self.wants.get("any"))
            .and_then(Value::as_u64)
            != Some(0)
    }

    fn send(&mut self, op: u8, data: &Value) {
        self.sequence = self.sequence.wrapping_add(1);
        let text = json!({ "op": op, "d": data, "seq": self.sequence }).to_string();
        let _ = self.sender.send(Message::text(text));
    }

    fn send_binary(&mut self, op: u8, payload: &[u8]) {
        self.sequence = self.sequence.wrapping_add(1);
        let mut bytes = self.sequence.to_be_bytes().to_vec();
        bytes.push(op);
        bytes.extend_from_slice(payload);
        let _ = self.sender.send(Message::binary(bytes));
    }
}

#[derive(Clone, Copy)]
enum Change {
    Add(ClientId),
    Remove(usize),
}

struct Group {
    epoch: u64,
    leaves: Vec<Option<ClientId>>,
}

impl Group {
    fn members(&self) -> Vec<ClientId> {
        self.leaves.iter().copied().flatten().collect()
    }

    fn apply(&mut self, change: Change) {
        self.epoch += 1;
        match change {
            Change::Add(client) => match self.leaves.iter_mut().find(|leaf| leaf.is_none()) {
                Some(leaf) => *leaf = Some(client),
                None => self.leaves.push(Some(client)),
            },
            Change::Remove(index) => {
                if let Some(leaf) = self.leaves.get_mut(index) {
                    *leaf = None;
                }
            }
        }
    }
}

struct Room {
    mailbox: Mailbox,
    crypto: OpenMlsRustCrypto,
    signer: SignatureKeyPair,
    external_sender: Vec<u8>,
    clients: BTreeMap<ClientId, Client>,
    next_audio: u32,
    group: Option<Group>,
    waiting: VecDeque<(ClientId, KeyPackage)>,
    pending: Option<Change>,
    transition: u16,
    unready: BTreeSet<ClientId>,
    notes: Arc<Mutex<Notes>>,
    line: Line,
    started: Instant,
}

fn attribute<'a>(offer: &'a str, name: &str) -> Option<&'a str> {
    offer.lines().find_map(|line| {
        line.strip_prefix("a=")?
            .strip_prefix(name)?
            .strip_prefix(':')
    })
}

fn video_mid(ssrc: u32) -> Mid {
    Mid::from(format!("v{ssrc}").as_str())
}

fn number(value: &Value, name: &str) -> u64 {
    value
        .get(name)
        .and_then(Value::as_str)
        .and_then(|text| text.parse().ok())
        .unwrap_or_default()
}

impl Room {
    fn new(mailbox: Mailbox, notes: Arc<Mutex<Notes>>) -> Result<Self, Problem> {
        let signer = SignatureKeyPair::new(SUITE.signature_algorithm())
            .map_err(|error| format!("no signing key: {error:?}"))?;
        let credential = BasicCredential::new(b"voice".to_vec());
        let external_sender = ExternalSender::new(signer.public().into(), credential.into())
            .tls_serialize_detached()?;
        Ok(Self {
            mailbox,
            crypto: OpenMlsRustCrypto::default(),
            signer,
            external_sender,
            clients: BTreeMap::new(),
            next_audio: 1,
            group: None,
            waiting: VecDeque::new(),
            pending: None,
            transition: 0,
            unready: BTreeSet::new(),
            notes,
            line: Line::default(),
            started: Instant::now(),
        })
    }

    async fn run(mut self, mut incoming: UnboundedReceiver<(ClientId, Incoming)>) {
        let mut tick = tokio::time::interval(TICK);
        loop {
            tokio::select! {
                message = incoming.recv() => {
                    let Some((client, message)) = message else { return };
                    if let Err(error) = self.receive(client, message).await {
                        warn!(%error, "fake voice server could not handle a message");
                    }
                }
                _ = tick.tick() => self.advance(),
            }
            if let Err(error) = self.flush().await {
                warn!(%error, "fake voice server lost a media connection");
            }
        }
    }

    async fn receive(&mut self, id: ClientId, message: Incoming) -> Result<(), Problem> {
        match message {
            Incoming::Opened(sender) => {
                let mut client = Client::new(sender);
                client.send(8, &json!({ "v": 9, "heartbeat_interval": 1_000.0 }));
                self.clients.insert(id, client);
            }
            Incoming::Text(message) => {
                let op = message
                    .get("op")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                let data = message.get("d").cloned().unwrap_or_default();
                self.text(id, op, &data).await?;
            }
            Incoming::Binary(bytes) => match bytes.split_first() {
                Some((26, package)) => self.key_package(id, package)?,
                Some((28, commit)) => self.commit(commit)?,
                Some(_) | None => {}
            },
            Incoming::Packet(source, packet) => {
                if let Some(media) = self.media(id) {
                    let received = Receive::new(Protocol::Udp, source, media.local, &packet)?;
                    media
                        .rtc
                        .handle_input(Input::Receive(Instant::now(), received))?;
                }
            }
            Incoming::Hired {
                messages,
                orders,
                user,
                group,
            } => self.hire(id, Client::new(messages), orders, (user, group)),
            Incoming::Camera(camera) => self.change_camera(id, camera),
            Incoming::Video(video) => self.broadcast(id, &video)?,
            Incoming::Sound(opus) => self.play(id, &opus),
            Incoming::Trouble(trouble) => self.line.trouble = trouble,
            Incoming::Closed => self.leave(id)?,
        }
        Ok(())
    }

    fn hire(
        &mut self,
        id: ClientId,
        mut client: Client,
        orders: UnboundedSender<Order>,
        (user, group): (u64, u64),
    ) {
        for other in self.clients.values_mut() {
            other.send(11, &json!({ "user_ids": [user.to_string()] }));
        }
        let ssrc = fastrand::u32(QUARTER_SSRC..2 * QUARTER_SSRC);
        client.orders = Some(orders);
        client.user = user;
        client.group = group;
        client.ssrc = Some(ssrc);
        client.send_binary(25, &self.external_sender);
        let others: Vec<ClientId> = self.clients.keys().copied().collect();
        self.clients.insert(id, client);
        for other in others {
            self.introduce(other, user, ssrc);
        }
    }

    fn change_camera(&mut self, id: ClientId, camera: Option<bool>) {
        let Some(client) = self.clients.get_mut(&id) else {
            return;
        };
        if client.camera == camera {
            return;
        }
        client.camera = camera;
        let others: Vec<ClientId> = self.clients.keys().copied().collect();
        for other in others {
            self.introduce_camera(other, id);
        }
    }

    fn introduce_camera(&mut self, to: ClientId, from: ClientId) {
        let Some((user, audio, ssrc, camera)) = self
            .clients
            .get(&from)
            .and_then(|from| Some((from.user, from.ssrc?, from.video_ssrc()?, from.camera)))
        else {
            return;
        };
        let Some(client) = self.clients.get_mut(&to).filter(|_| to != from) else {
            return;
        };
        if let Some(media) = &mut client.media {
            let mut api = media.rtc.direct_api();
            if api.stream_tx(&ssrc.into()).is_none() {
                let mid = video_mid(ssrc);
                api.declare_media(mid, MediaKind::Video);
                api.declare_stream_tx(ssrc.into(), Some((ssrc + 1).into()), mid, None);
            }
        }
        let streams: Vec<Value> = camera
            .iter()
            .map(|active| {
                json!({
                    "type": "video", "rid": "100", "ssrc": ssrc, "rtx_ssrc": ssrc + 1,
                    "quality": 100, "active": active,
                })
            })
            .collect();
        client.send(
            12,
            &json!({
                "user_id": user.to_string(), "audio_ssrc": audio,
                "video_ssrc": if camera.is_some() { ssrc } else { 0 }, "streams": streams,
            }),
        );
    }

    fn broadcast(&mut self, from: ClientId, video: &Outgoing) -> Result<(), Problem> {
        let Some(ssrc) = self.clients.get(&from).and_then(Client::video_ssrc) else {
            return Ok(());
        };
        let (payload_type, packets) = match video.codec {
            VideoCodec::H264 => {
                let packets = H264Packetizer::default().packetize(VIDEO_PAYLOAD, &video.data)?;
                (H264, packets)
            }
            VideoCodec::Vp8 => {
                let packets = Vp8Packetizer::default().packetize(VIDEO_PAYLOAD, &video.data)?;
                (VP8, packets)
            }
        };
        let now = Instant::now();
        let time = u32::try_from((self.started.elapsed().as_millis() * 90) & 0xFFFF_FFFF)?;
        for client in self.others(from).filter(|client| client.wants(ssrc)) {
            let mut left = packets.len();
            for packet in &packets {
                left -= 1;
                let sequence = client.next(ssrc);
                let Some(media) = &mut client.media else {
                    break;
                };
                if let Some(stream) = media.rtc.direct_api().stream_tx(&ssrc.into()) {
                    stream.write_rtp(
                        RtpWrite::new(
                            Pt::from(payload_type),
                            sequence.into(),
                            time,
                            now,
                            packet.clone(),
                        )
                        .marker(left == 0)
                        .nackable(true),
                    );
                }
            }
        }
        Ok(())
    }

    fn play(&mut self, from: ClientId, opus: &[u8]) {
        let Some(ssrc) = self.clients.get(&from).and_then(|client| client.ssrc) else {
            return;
        };
        for client in self.others(from) {
            let sequence = client.next(ssrc);
            let time = u32::try_from((sequence * 960) & 0xFFFF_FFFF).unwrap_or_default();
            if let Some(media) = &mut client.media
                && let Some(stream) = media.rtc.direct_api().stream_tx(&ssrc.into())
            {
                let now = Instant::now();
                stream.write_rtp(RtpWrite::new(
                    Pt::from(OPUS),
                    sequence.into(),
                    time,
                    now,
                    opus.to_vec(),
                ));
            }
        }
    }

    fn note(&self, change: impl FnOnce(&mut Notes)) {
        change(&mut self.notes.lock().unwrap_or_else(PoisonError::into_inner));
    }

    fn media(&mut self, id: ClientId) -> Option<&mut Media> {
        self.clients.get_mut(&id)?.media.as_mut()
    }

    fn others(&mut self, id: ClientId) -> impl Iterator<Item = &mut Client> {
        self.clients
            .iter_mut()
            .filter(move |(other, client)| **other != id && client.user != 0)
            .map(|(_, client)| client)
    }

    async fn text(&mut self, id: ClientId, op: u64, data: &Value) -> Result<(), Problem> {
        match op {
            0 => self.identify(id, data),
            1 => {
                let offer = data.get("data").and_then(Value::as_str).unwrap_or_default();
                self.offer(id, offer).await?;
            }
            3 => {
                if let Some(client) = self.clients.get_mut(&id) {
                    client.send(6, data);
                }
            }
            5 => self.speaking(id, data),
            15 => {
                if let Some(client) = self.clients.get_mut(&id) {
                    client.wants = data.clone();
                    let user = client.user;
                    self.note(|notes| {
                        notes.wants.insert(user, data.clone());
                    });
                }
            }
            12 => {
                if let Some(user) = self.clients.get(&id).map(|client| client.user) {
                    self.note(|notes| {
                        notes.videos.insert(user, data.clone());
                    });
                }
            }
            23 => {
                self.unready.remove(&id);
                self.maybe_execute();
            }
            _ => {}
        }
        Ok(())
    }

    fn identify(&mut self, id: ClientId, data: &Value) {
        let user = number(data, "user_id");
        for other in self.others(id) {
            other.send(11, &json!({ "user_ids": [user.to_string()] }));
        }
        let here: Vec<String> = self
            .others(id)
            .map(|other| other.user.to_string())
            .collect();
        if let Some(client) = self.clients.get_mut(&id) {
            client.user = user;
            let audio = self.next_audio;
            self.next_audio += 3;
            client.assigned = audio;
            let stream = data.pointer("/streams/0/type").and_then(Value::as_str);
            client.group = if stream == Some("screen") {
                number(data, "server_id").saturating_sub(1)
            } else {
                number(data, "channel_id")
            };
            client.send(
                2,
                &json!({
                    "ssrc": audio, "ip": "127.0.0.1", "port": 1, "modes": [],
                    "experiments": [], "streams": [{"ssrc": audio + 1,"rtx_ssrc": audio + 2, "quality": 100, "rid":"100", "type":stream}],
                }),
            );
            if !here.is_empty() {
                client.send(11, &json!({ "user_ids": here }));
            }
        }
    }

    async fn offer(&mut self, id: ClientId, offer: &str) -> Result<(), Problem> {
        let find = |name| attribute(offer, name).ok_or("incomplete offer");
        let (hash, digest) = find("fingerprint")?
            .split_once(' ')
            .ok_or("incomplete offer")?;
        let mut extensions = ExtensionMap::empty();
        extensions.set(1, Extension::AudioLevel);
        extensions.set(3, Extension::TransportSequenceNumber);
        let mut config = Rtc::builder()
            .set_rtp_mode(true)
            .set_ice_lite(true)
            .clear_codecs()
            .enable_opus(true, false)
            .enable_vp8(true)
            .set_extension_map(extensions);
        config
            .codec_config()
            .add_h264(Pt::from(H264), Some(Pt::from(H264_RTX)), true, BASELINE);
        let mut rtc = config.build(Instant::now());
        let socket = Arc::new(UdpSocket::bind("127.0.0.1:0").await?);
        let local = socket.local_addr()?;
        rtc.add_local_candidate(Candidate::host(local, Protocol::Udp)?);
        let mut api = rtc.direct_api();
        api.declare_media(Mid::from("0"), MediaKind::Audio);
        api.set_ice_controlling(false);
        api.set_remote_ice_credentials(IceCreds {
            ufrag: find("ice-ufrag")?.to_owned(),
            pass: find("ice-pwd")?.to_owned(),
        });
        api.set_remote_fingerprint(Fingerprint {
            hash_func: hash.to_owned(),
            bytes: digest
                .split(':')
                .map(|byte| u8::from_str_radix(byte, 16))
                .collect::<Result<_, _>>()?,
        });
        api.start_dtls(false)?;
        let IceCreds { ufrag, pass } = api.local_ice_credentials();
        let fingerprint = api.local_dtls_fingerprint().to_string();
        let port = local.port();
        let answer = format!(
            "m=audio {port} ICE/SDP\na=fingerprint:{fingerprint}\nc=IN IP4 127.0.0.1\na=rtcp:{port}\na=ice-ufrag:{ufrag}\na=ice-pwd:{pass}\na=fingerprint:{fingerprint}\na=candidate:1 1 UDP 4261412862 127.0.0.1 {port} typ host\n"
        );
        let reader = tokio::spawn(read(id, Arc::clone(&socket), self.mailbox.clone()));
        let external_sender = self.external_sender.clone();
        if let Some(client) = self.clients.get_mut(&id) {
            let video = client.assigned + 1;
            let mid = video_mid(video);
            let mut api = rtc.direct_api();
            api.declare_media(mid, MediaKind::Video);
            api.expect_stream_rx(video.into(), Some((video + 1).into()), mid, None);
            client.media = Some(Media {
                rtc,
                socket,
                local,
                reader,
            });
            client.send(
                4,
                &json!({
                    "audio_codec": "opus", "video_codec": "VP8", "sdp": answer,
                    "media_session_id": "fake", "dave_protocol_version": 1,
                }),
            );
            client.send_binary(25, &external_sender);
        }
        let known: Vec<(u64, u32)> = self
            .others(id)
            .filter_map(|other| Some((other.user, other.ssrc?)))
            .collect();
        for (user, ssrc) in known {
            self.introduce(id, user, ssrc);
        }
        let cameras: Vec<ClientId> = self
            .clients
            .iter()
            .filter(|(_, client)| client.camera.is_some())
            .map(|(id, _)| *id)
            .collect();
        for camera in cameras {
            self.introduce_camera(id, camera);
        }
        Ok(())
    }

    fn introduce(&mut self, to: ClientId, user: u64, ssrc: u32) {
        let Some(client) = self.clients.get_mut(&to) else {
            return;
        };
        if let Some(media) = &mut client.media {
            let mid = Mid::from(ssrc.to_string().as_str());
            let mut api = media.rtc.direct_api();
            api.remove_media(mid);
            api.declare_media(mid, MediaKind::Audio);
            api.declare_stream_tx(ssrc.into(), None, mid, None);
        }
        client.send(
            5,
            &json!({ "user_id": user.to_string(), "ssrc": ssrc, "speaking": 1 }),
        );
    }

    fn speaking(&mut self, id: ClientId, data: &Value) {
        let ssrc = data
            .get("ssrc")
            .and_then(Value::as_u64)
            .and_then(|ssrc| u32::try_from(ssrc).ok());
        let (Some(ssrc), Some(client)) = (ssrc, self.clients.get_mut(&id)) else {
            return;
        };
        client.ssrc = Some(ssrc);
        let user = client.user;
        if let Some(media) = &mut client.media {
            media
                .rtc
                .direct_api()
                .expect_stream_rx(ssrc.into(), None, Mid::from("0"), None);
        }
        let others: Vec<ClientId> = self
            .clients
            .keys()
            .copied()
            .filter(|other| *other != id)
            .collect();
        for other in others {
            self.introduce(other, user, ssrc);
        }
    }

    fn key_package(&mut self, id: ClientId, package: &[u8]) -> Result<(), Problem> {
        let package = KeyPackageIn::tls_deserialize_exact_bytes(package)?
            .validate(self.crypto.crypto(), ProtocolVersion::Mls10)?;
        self.waiting.retain(|(waiting, _)| *waiting != id);
        self.waiting.push_back((id, package));
        self.next_change()
    }

    fn next_change(&mut self) -> Result<(), Problem> {
        if self.pending.is_some() || !self.unready.is_empty() {
            return Ok(());
        }
        if self.group.is_none() {
            if self.waiting.len() < 2 {
                return Ok(());
            }
            self.group = self.waiting.pop_front().map(|(creator, _)| Group {
                epoch: 0,
                leaves: vec![Some(creator)],
            });
        }
        let Some((id, package)) = self.waiting.pop_front() else {
            return Ok(());
        };
        self.propose(Change::Add(id), |group, epoch, signer| {
            Ok(ExternalProposal::new_add::<OpenMlsRustCrypto>(
                package,
                group,
                epoch,
                signer,
                SenderExtensionIndex::new(0),
            )?)
        })
    }

    fn propose(
        &mut self,
        change: Change,
        proposal: impl FnOnce(GroupId, GroupEpoch, &SignatureKeyPair) -> Result<MlsMessageOut, Problem>,
    ) -> Result<(), Problem> {
        let Some(group) = &self.group else {
            return Ok(());
        };
        let members = group.members();
        let id = self
            .clients
            .values()
            .map(|client| client.group)
            .find(|group| *group != 0)
            .unwrap_or_default();
        let message = proposal(
            GroupId::from_slice(&id.to_be_bytes()),
            GroupEpoch::from(group.epoch),
            &self.signer,
        )?
        .tls_serialize_detached()?;
        let mut payload = vec![0];
        payload.extend(VLBytes::from(message).tls_serialize_detached()?);
        self.pending = Some(change);
        for member in members {
            if let Some(client) = self.clients.get_mut(&member) {
                client.send_binary(27, &payload);
            }
        }
        Ok(())
    }

    fn commit(&mut self, message: &[u8]) -> Result<(), Problem> {
        let (Some(change), Some(group)) = (self.pending.take(), &mut self.group) else {
            return Ok(());
        };
        let (_, welcome) = MlsMessageIn::tls_deserialize_bytes(message)?;
        let commit = message
            .get(..message.len() - welcome.len())
            .unwrap_or_default();
        let members = group.members();
        group.apply(change);
        self.transition = if group.epoch == 1 {
            0
        } else {
            self.transition + 1
        };
        let transition = self.transition.to_be_bytes();
        let packed = |message: &[u8]| [&transition[..], message].concat();
        for member in members {
            if let Some(client) = self.clients.get_mut(&member) {
                client.send_binary(29, &packed(commit));
            }
        }
        if let Change::Add(added) = change
            && let Some(client) = self.clients.get_mut(&added)
        {
            client.send_binary(30, &packed(welcome));
        }
        if self.transition != 0 {
            self.unready = group.members().into_iter().collect();
            return Ok(());
        }
        self.next_change()
    }

    fn maybe_execute(&mut self) {
        if !self.unready.is_empty() {
            return;
        }
        let members = self.group.as_ref().map(Group::members).unwrap_or_default();
        for member in members {
            if let Some(client) = self.clients.get_mut(&member) {
                client.send(22, &json!({ "transition_id": self.transition }));
            }
        }
        if let Err(error) = self.next_change() {
            warn!(%error, "fake voice server could not change the group");
        }
    }

    fn leave(&mut self, id: ClientId) -> Result<(), Problem> {
        let Some(gone) = self.clients.remove(&id) else {
            return Ok(());
        };
        self.waiting.retain(|(waiting, _)| *waiting != id);
        self.unready.remove(&id);
        for other in self.clients.values_mut() {
            other.send(13, &json!({ "user_id": gone.user.to_string() }));
        }
        let Some(group) = &self.group else {
            return Ok(());
        };
        let Some(index) = group.leaves.iter().position(|leaf| *leaf == Some(id)) else {
            return Ok(());
        };
        if group.members().len() == 1 {
            self.group = None;
            self.pending = None;
            return Ok(());
        }
        let leaf = LeafNodeIndex::new(u32::try_from(index)?);
        self.propose(Change::Remove(index), |group, epoch, signer| {
            Ok(ExternalProposal::new_remove::<OpenMlsRustCrypto>(
                leaf,
                group,
                epoch,
                signer,
                SenderExtensionIndex::new(0),
            )?)
        })
    }

    fn advance(&mut self) {
        for media in self
            .clients
            .values_mut()
            .filter_map(|client| client.media.as_mut())
        {
            if let Err(error) = media.rtc.handle_input(Input::Timeout(Instant::now())) {
                warn!(%error, "fake voice server clock problem");
            }
        }
    }

    async fn flush(&mut self) -> Result<(), Problem> {
        loop {
            let mut heard = Vec::new();
            let mut unclear = Vec::new();
            for (id, client) in &mut self.clients {
                let Some(media) = &mut client.media else {
                    continue;
                };
                loop {
                    match media.rtc.poll_output()? {
                        Output::Timeout(_) => break,
                        Output::Transmit(packet) => {
                            for bytes in self.line.carry(*id, packet.contents.to_vec()) {
                                media.socket.send_to(&bytes, packet.destination).await?;
                            }
                        }
                        Output::Event(event) => {
                            if let Event::RtpPacket(packet) = event {
                                heard.push((*id, packet));
                            } else if let Event::KeyframeRequest(request) = event {
                                unclear.push(request.mid);
                            }
                        }
                    }
                }
            }
            for mid in unclear {
                self.renew(mid);
            }
            if heard.is_empty() {
                return Ok(());
            }
            for (from, packet) in heard {
                self.forward(from, &packet);
            }
        }
    }

    fn renew(&self, mid: Mid) {
        self.note(|notes| notes.keyframes += 1);
        let camera = self
            .clients
            .values()
            .find(|client| client.video_ssrc().map(video_mid) == Some(mid));
        if let Some(orders) = camera.and_then(|camera| camera.orders.as_ref()) {
            let _ = orders.send(Order::Keyframe);
        }
    }

    fn forward(&mut self, from: ClientId, packet: &RtpPacket) {
        let ssrc = *packet.header.ssrc;
        if let Some(client) = self.clients.get(&from)
            && ssrc == client.assigned + 1
        {
            if packet.header.marker && packet.header.payload_type == Pt::from(VP8) {
                self.note(|notes| *notes.frames.entry(client.user).or_default() += 1);
            }
            return;
        }
        for media in self
            .others(from)
            .filter(|client| client.wants(ssrc))
            .filter_map(|client| client.media.as_mut())
        {
            let mut api = media.rtc.direct_api();
            if let Some(stream) = api.stream_tx(&packet.header.ssrc) {
                stream.write_rtp(
                    RtpWrite::new(
                        packet.header.payload_type,
                        packet.seq_no,
                        packet.header.timestamp,
                        Instant::now(),
                        Arc::clone(&packet.payload),
                    )
                    .ext_vals(packet.header.ext_vals.clone()),
                );
            }
        }
    }
}

async fn read(id: ClientId, socket: Arc<UdpSocket>, mailbox: Mailbox) {
    let mut buffer = vec![0; LARGEST_PACKET];
    while let Ok((length, source)) = socket.recv_from(&mut buffer).await {
        let packet = buffer.get(..length).unwrap_or_default().to_vec();
        if mailbox
            .send((id, Incoming::Packet(source, packet)))
            .is_err()
        {
            return;
        }
    }
}
