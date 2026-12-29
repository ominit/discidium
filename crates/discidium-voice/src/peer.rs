use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use discidium_model::UserId;
use str0m::config::Fingerprint;
use str0m::format::CodecConfig;
use str0m::media::{KeyframeRequestKind, MediaKind, Mid, Pt};
use str0m::net::{Protocol, Receive};
use str0m::rtp::{
    Extension, ExtensionMap, ExtensionValues, RtpPacket, RtpWrite, SeqNo, Ssrc, VideoOrientation,
};
use str0m::unversioned::{Packetizer, Vp8Packetizer};
use str0m::{Candidate, Event, IceConnectionState, IceCreds, Input, Output, Rtc};
use tracing::debug;

use crate::signal::Assignment;
use crate::video::{Layer, Packet};
use crate::{Codec, Frame, Heard, Purpose, Stats, Turn};

pub const OPUS: u8 = 111;
pub const VP8: u8 = 96;
pub const VP8_RTX: u8 = 97;
pub const H264: u8 = 102;
pub const H264_RTX: u8 = 103;

const UFRAG: usize = 4;
const VIDEO_PAYLOAD: usize = 1_100;
const FIRST_SEQUENCE: u16 = 1 << 15;
const AUDIO_LEVEL: u8 = 1;
const TRANSPORT_SEQUENCE: u8 = 3;
const ORIENTATION: u8 = 13;
const BASELINE: u32 = 0x42_E0_1F;

const EXTENSIONS: &str = "a=extmap:1 urn:ietf:params:rtp-hdrext:ssrc-audio-level
a=extmap:2 http://www.webrtc.org/experiments/rtp-hdrext/abs-send-time
a=extmap:3 http://www.ietf.org/id/draft-holmer-rmcat-transport-wide-cc-extensions-01
a=extmap:4 urn:ietf:params:rtp-hdrext:sdes:mid
a=rtpmap:111 opus/48000/2
a=extmap:14 urn:ietf:params:rtp-hdrext:toffset
a=extmap:13 urn:3gpp:video-orientation
a=extmap:5 http://www.webrtc.org/experiments/rtp-hdrext/playout-delay
a=extmap:6 http://www.webrtc.org/experiments/rtp-hdrext/video-content-type
a=extmap:7 http://www.webrtc.org/experiments/rtp-hdrext/video-timing
a=extmap:8 http://www.webrtc.org/experiments/rtp-hdrext/color-space
a=extmap:10 urn:ietf:params:rtp-hdrext:sdes:rtp-stream-id
a=extmap:11 urn:ietf:params:rtp-hdrext:sdes:repaired-rtp-stream-id
a=rtpmap:96 VP8/90000
a=rtpmap:97 rtx/90000";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Rtc(#[from] str0m::RtcError),
    #[error(transparent)]
    Packet(#[from] str0m::error::NetError),
    #[error(transparent)]
    Ice(#[from] str0m::error::IceError),
    #[error("the voice server's answer has no {0}")]
    Answer(&'static str),
}

pub struct Answer {
    credentials: IceCreds,
    fingerprint: Fingerprint,
    candidate: Candidate,
}

impl Answer {
    pub fn parse(sdp: &str) -> Result<Self, Error> {
        let find = |name: &'static str| {
            sdp.lines()
                .find_map(|line| {
                    let rest = line.trim().strip_prefix("a=")?.strip_prefix(name)?;
                    rest.strip_prefix(':')
                })
                .ok_or(Error::Answer(name))
        };
        let (hash, digest) = find("fingerprint")?
            .split_once(' ')
            .ok_or(Error::Answer("fingerprint"))?;
        let bytes = digest
            .split(':')
            .map(|byte| u8::from_str_radix(byte, 16).ok())
            .collect::<Option<Vec<u8>>>()
            .ok_or(Error::Answer("fingerprint"))?;
        Ok(Self {
            credentials: IceCreds {
                ufrag: find("ice-ufrag")?.to_owned(),
                pass: find("ice-pwd")?.to_owned(),
            },
            fingerprint: Fingerprint {
                hash_func: hash.to_lowercase(),
                bytes,
            },
            candidate: Candidate::from_sdp_string(&format!("candidate:{}", find("candidate")?))?,
        })
    }

    pub fn address(&self) -> SocketAddr {
        self.candidate.addr()
    }
}

pub enum Step {
    Send(Vec<u8>),
    Connected,
    Disconnected,
    Keyframe,
    Stats(Stats),
    Heard(Heard),
    Video { ssrc: u32, packet: Packet },
    Wait(Instant),
}

struct Publisher {
    stream: Assignment,
    mid: Mid,
    sequence: SeqNo,
}

pub struct Peer {
    rtc: Rtc,
    ssrc: Ssrc,
    sequence: SeqNo,
    publisher: Option<Publisher>,
    listeners: u32,
    users: BTreeMap<u32, (UserId, Mid)>,
    videos: BTreeMap<u32, Mid>,
}

fn sample(stats: str0m::stats::PeerStats) -> Option<Stats> {
    let pair = stats.selected_candidate_pair?;
    let ms = |micros: u128| u32::try_from((micros + 500) / 1_000).unwrap_or(u32::MAX);
    let ping_ms = ms(pair.current_round_trip_time?.as_micros());
    let average_ms = pair
        .total_round_trip_time
        .as_micros()
        .checked_div(u128::from(pair.responses_received))
        .map_or(ping_ms, ms);
    Some(Stats {
        at: stats.timestamp,
        ping_ms,
        average_ms,
        responses: pair.responses_received,
        outbound_loss: stats.egress_loss_fraction,
        sent: stats.peer_bytes_tx,
        received: stats.peer_bytes_rx,
    })
}

fn codecs(config: &mut CodecConfig) {
    config.enable_opus(true, false);
    config.enable_vp8(true);
    config.add_h264(Pt::from(H264), Some(Pt::from(H264_RTX)), true, BASELINE);
}

fn video(packet: &RtpPacket) -> Option<Packet> {
    let codec = match *packet.header.payload_type {
        H264 => Codec::H264,
        VP8 => Codec::Vp8,
        _ => return None,
    };
    let turn = packet
        .header
        .ext_vals
        .video_orientation
        .map(|orientation| match orientation {
            VideoOrientation::Deg0 => Turn::Upright,
            VideoOrientation::Deg90 => Turn::Right,
            VideoOrientation::Deg180 => Turn::Half,
            VideoOrientation::Deg270 => Turn::Left,
        });
    Some(Packet {
        sequence: *packet.seq_no,
        time: packet.time.numer(),
        marker: packet.header.marker,
        codec,
        turn,
        payload: std::sync::Arc::clone(&packet.payload),
    })
}

impl Peer {
    pub fn new(now: Instant, purpose: Purpose) -> Self {
        let mut extensions = ExtensionMap::empty();
        extensions.set(AUDIO_LEVEL, Extension::AudioLevel);
        extensions.set(TRANSPORT_SEQUENCE, Extension::TransportSequenceNumber);
        extensions.set(ORIENTATION, Extension::VideoOrientation);
        let mut config = Rtc::builder()
            .set_rtp_mode(true)
            .set_stats_interval((purpose == Purpose::Call).then_some(Duration::from_secs(1)))
            .clear_codecs()
            .set_extension_map(extensions);
        codecs(config.codec_config());
        let mut rtc = config.build(now);
        let mid = Mid::from("0");
        let mut api = rtc.direct_api();
        let mut credentials = api.local_ice_credentials();
        credentials.ufrag.truncate(UFRAG);
        api.set_local_ice_credentials(credentials);
        api.set_ice_controlling(true);
        api.enable_twcc_feedback();
        api.declare_media(mid, MediaKind::Audio);
        let ssrc = api.new_ssrc();
        api.declare_stream_tx(ssrc, None, mid, None);
        Self {
            rtc,
            ssrc,
            sequence: u64::from(fastrand::u16(..FIRST_SEQUENCE)).into(),
            publisher: None,
            listeners: 0,
            users: BTreeMap::new(),
            videos: BTreeMap::new(),
        }
    }

    fn next_mid(&mut self) -> Mid {
        self.listeners += 1;
        Mid::from(self.listeners.to_string().as_str())
    }

    pub fn assign(&mut self, stream: Option<Assignment>) {
        if self.assignment() == stream.as_ref() {
            return;
        }
        if let Some(previous) = self.publisher.take() {
            self.rtc.direct_api().remove_media(previous.mid);
        }
        let Some(stream) = stream else {
            return;
        };
        let mid = self.next_mid();
        let mut api = self.rtc.direct_api();
        api.remove_stream_tx(self.ssrc);
        self.ssrc = stream.audio.into();
        api.declare_stream_tx(self.ssrc, None, Mid::from("0"), None);
        api.declare_media(mid, MediaKind::Video);
        api.declare_stream_tx(stream.video.into(), stream.rtx.map(Ssrc::from), mid, None);
        self.publisher = Some(Publisher {
            stream,
            mid,
            sequence: u64::from(fastrand::u16(..FIRST_SEQUENCE)).into(),
        });
    }

    pub fn assignment(&self) -> Option<&Assignment> {
        Some(&self.publisher.as_ref()?.stream)
    }

    pub fn watch(&mut self, layer: Layer) {
        if self.videos.contains_key(&layer.ssrc) {
            return;
        }
        let mid = self.next_mid();
        self.videos.insert(layer.ssrc, mid);
        let mut api = self.rtc.direct_api();
        api.declare_media(mid, MediaKind::Video);
        api.expect_stream_rx(layer.ssrc.into(), Some(layer.rtx.into()), mid, None);
    }

    pub fn unwatch(&mut self, ssrc: u32) {
        if let Some(mid) = self.videos.remove(&ssrc) {
            self.rtc.direct_api().remove_media(mid);
        }
    }

    pub fn ask_keyframe(&mut self, ssrc: u32) {
        if let Some(stream) = self.rtc.direct_api().stream_rx(&ssrc.into()) {
            stream.request_keyframe(KeyframeRequestKind::Pli);
        }
    }

    pub fn ssrc(&self) -> u32 {
        *self.ssrc
    }

    pub fn offer(&mut self) -> String {
        let api = self.rtc.direct_api();
        let IceCreds { ufrag, pass } = api.local_ice_credentials();
        let fingerprint = api.local_dtls_fingerprint();
        format!(
            "a=extmap-allow-mixed\na=ice-ufrag:{ufrag}\na=ice-pwd:{pass}\na=ice-options:trickle\na=fingerprint:{fingerprint}\n{EXTENSIONS}"
        )
    }

    pub fn accept(&mut self, answer: Answer, local: SocketAddr) -> Result<(), Error> {
        self.rtc
            .add_local_candidate(Candidate::host(local, Protocol::Udp)?);
        self.rtc.add_remote_candidate(answer.candidate);
        let mut api = self.rtc.direct_api();
        api.set_remote_ice_credentials(answer.credentials);
        api.set_remote_fingerprint(answer.fingerprint);
        api.start_dtls(true)?;
        Ok(())
    }

    pub fn listen(&mut self, user: UserId, ssrc: u32) {
        let known = self
            .users
            .get(&ssrc)
            .is_some_and(|(known, _)| *known == user);
        if ssrc == 0 || known {
            return;
        }
        debug!(%user, ssrc, "listening to someone");
        self.forget(user);
        let mid = self.next_mid();
        self.users.insert(ssrc, (user, mid));
        let mut api = self.rtc.direct_api();
        api.declare_media(mid, MediaKind::Audio);
        api.expect_stream_rx(ssrc.into(), None, mid, None);
    }

    pub fn forget(&mut self, user: UserId) {
        let gone: Vec<Mid> = self
            .users
            .extract_if(.., |_, (known, _)| *known == user)
            .map(|(_, (_, mid))| mid)
            .collect();
        for mid in gone {
            self.rtc.direct_api().remove_media(mid);
        }
    }

    pub fn send(&mut self, now: Instant, frame: &Frame, payload: Vec<u8>) {
        let mut api = self.rtc.direct_api();
        let Some(stream) = api.stream_tx(&self.ssrc) else {
            return;
        };
        let extensions = ExtensionValues {
            audio_level: Some(frame.level),
            voice_activity: Some(frame.voice),
            ..ExtensionValues::default()
        };
        let sequence = self.sequence.inc();
        stream.write_rtp(
            RtpWrite::new(Pt::from(OPUS), sequence, frame.time, now, payload).ext_vals(extensions),
        );
    }

    pub fn send_video(&mut self, now: Instant, time: u32, payload: &[u8]) -> bool {
        let Some(publisher) = &mut self.publisher else {
            return false;
        };
        let mut api = self.rtc.direct_api();
        let Some(stream) = api.stream_tx(&publisher.stream.video.into()) else {
            return false;
        };
        let Ok(packets) = Vp8Packetizer::default().packetize(VIDEO_PAYLOAD, payload) else {
            return false;
        };
        let count = packets.len();
        for (index, packet) in packets.into_iter().enumerate() {
            let sequence = publisher.sequence.inc();
            stream.write_rtp(
                RtpWrite::new(Pt::from(VP8), sequence, time, now, packet)
                    .marker(index + 1 == count)
                    .nackable(publisher.stream.rtx.is_some()),
            );
        }
        count > 0
    }

    pub fn stop_video(&mut self) {
        if let Some(publisher) = &self.publisher
            && let Some(stream) = self
                .rtc
                .direct_api()
                .stream_tx(&publisher.stream.video.into())
        {
            stream.set_rtx_cache(1_000, Duration::from_secs(3), Some(0.15));
        }
    }

    pub fn receive(
        &mut self,
        now: Instant,
        source: SocketAddr,
        destination: SocketAddr,
        packet: &[u8],
    ) -> Result<(), Error> {
        let received = Receive::new(Protocol::Udp, source, destination, packet)?;
        Ok(self.rtc.handle_input(Input::Receive(now, received))?)
    }

    pub fn advance(&mut self, now: Instant) -> Result<(), Error> {
        Ok(self.rtc.handle_input(Input::Timeout(now))?)
    }

    pub fn poll(&mut self) -> Result<Step, Error> {
        loop {
            let event = match self.rtc.poll_output()? {
                Output::Timeout(at) => return Ok(Step::Wait(at)),
                Output::Transmit(transmit) => {
                    return Ok(Step::Send(transmit.contents.to_vec()));
                }
                Output::Event(event) => event,
            };
            if let Event::Connected = event {
                return Ok(Step::Connected);
            }
            if let Event::IceConnectionStateChange(IceConnectionState::Disconnected) = event {
                return Ok(Step::Disconnected);
            }
            if let Event::KeyframeRequest(request) = &event
                && self
                    .publisher
                    .as_ref()
                    .is_some_and(|publisher| publisher.mid == request.mid)
            {
                return Ok(Step::Keyframe);
            }
            if let Event::PeerStats(stats) = event {
                if let Some(sample) = sample(stats) {
                    return Ok(Step::Stats(sample));
                }
                continue;
            }
            let Event::RtpPacket(packet) = event else {
                continue;
            };
            let ssrc = *packet.header.ssrc;
            if self.videos.contains_key(&ssrc) {
                if let Some(packet) = video(&packet) {
                    return Ok(Step::Video { ssrc, packet });
                }
            } else if let Some((user, _)) = self.users.get(&ssrc)
                && *packet.header.payload_type == OPUS
                && !packet.payload.is_empty()
            {
                return Ok(Step::Heard(Heard {
                    user: *user,
                    sequence: *packet.seq_no,
                    time: packet.time.numer(),
                    level: packet.header.ext_vals.audio_level,
                    opus: packet.payload.to_vec(),
                }));
            }
        }
    }
}

#[cfg(test)]
mod tests;
