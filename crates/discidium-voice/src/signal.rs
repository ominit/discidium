use discidium_model::UserId;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::peer::{H264, H264_RTX, OPUS, VP8, VP8_RTX};
use crate::video::{Layer, Wants};
use crate::{Config, MAX_VIDEO_BITRATE, Purpose};

pub const VERSION: u8 = 9;
pub const DAVE_VERSION: u16 = 1;
pub const KEY_PACKAGE: u8 = 26;
pub const COMMIT_WELCOME: u8 = 28;
const BEST: u8 = 100;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("unreadable voice message: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the voice message for op {0} is too short")]
    Short(u8),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Received {
    pub sequence: Option<u16>,
    pub signal: Signal,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Signal {
    Hello {
        interval_ms: u64,
    },
    Ready(Option<Assignment>),
    VideoCodec(String),
    Session(SessionDescription),
    HeartbeatRequest,
    HeartbeatAck,
    Resumed,
    Speaking {
        user: UserId,
        ssrc: u32,
        on: bool,
    },
    Video {
        user: UserId,
        audio: u32,
        layers: Vec<Layer>,
    },
    Joined(Vec<UserId>),
    Left(UserId),
    PrepareTransition {
        id: u16,
        version: u16,
    },
    ExecuteTransition {
        id: u16,
    },
    PrepareEpoch {
        epoch: u64,
        version: u16,
    },
    ExternalSender(Vec<u8>),
    Proposals(Vec<u8>),
    Commit {
        transition: u16,
        message: Vec<u8>,
    },
    Welcome {
        transition: u16,
        message: Vec<u8>,
    },
    Other(u8),
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct SessionDescription {
    pub sdp: String,
    pub dave_protocol_version: u16,
    pub video_codec: Option<String>,
}

#[derive(Deserialize)]
struct Payload {
    op: u8,
    #[serde(default)]
    d: Value,
    #[serde(default)]
    seq: Option<u16>,
}

#[derive(Deserialize)]
struct Hello {
    heartbeat_interval: f64,
}

#[derive(Deserialize)]
struct Ready {
    ssrc: u32,
    #[serde(default)]
    streams: Vec<VideoStream>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Assignment {
    pub audio: u32,
    pub video: u32,
    pub rtx: Option<u32>,
    pub quality: u8,
    pub rid: String,
}

impl Ready {
    fn assignment(self) -> Option<Assignment> {
        let audio = self.ssrc;
        let stream = self
            .streams
            .into_iter()
            .filter(|stream| audio != 0 && stream.ssrc != 0 && stream.ssrc != audio)
            .max_by_key(|stream| (stream.rid.as_deref() == Some("100"), stream.quality))?;
        Some(Assignment {
            audio,
            video: stream.ssrc,
            rtx: stream
                .rtx_ssrc
                .filter(|&rtx| rtx != 0 && rtx != audio && rtx != stream.ssrc),
            quality: stream.quality.unwrap_or(BEST),
            rid: stream.rid.unwrap_or_else(|| "100".to_owned()),
        })
    }
}

#[derive(Deserialize)]
struct Speaking {
    user_id: UserId,
    ssrc: u32,
    speaking: u32,
}

#[derive(Deserialize)]
struct Video {
    user_id: UserId,
    audio_ssrc: u32,
    #[serde(default)]
    video_ssrc: u32,
    #[serde(default)]
    streams: Vec<VideoStream>,
}

#[derive(Deserialize)]
struct VideoStream {
    rid: Option<String>,
    #[serde(default)]
    ssrc: u32,
    #[serde(default)]
    rtx_ssrc: Option<u32>,
    #[serde(default)]
    quality: Option<u8>,
    #[serde(default)]
    active: Option<bool>,
}

impl Video {
    fn layers(&self) -> Vec<Layer> {
        if self.video_ssrc == 0 {
            return Vec::new();
        }
        let layer = |ssrc: u32, stream: Option<&VideoStream>| Layer {
            ssrc,
            rtx: stream
                .and_then(|stream| stream.rtx_ssrc)
                .filter(|rtx| *rtx != 0)
                .unwrap_or(ssrc.wrapping_add(1)),
            quality: stream.and_then(|stream| stream.quality).unwrap_or(BEST),
            active: stream.and_then(|stream| stream.active).unwrap_or(true),
        };
        let mut layers: Vec<Layer> = self
            .streams
            .iter()
            .filter(|stream| stream.ssrc != 0)
            .map(|stream| layer(stream.ssrc, Some(stream)))
            .collect();
        if !layers.iter().any(|layer| layer.ssrc == self.video_ssrc) {
            layers.push(layer(self.video_ssrc, None));
        }
        layers.sort_by_key(|layer| layer.ssrc);
        layers.dedup_by_key(|layer| layer.ssrc);
        layers
    }
}

#[derive(Deserialize)]
struct Users {
    user_ids: Vec<UserId>,
}

#[derive(Deserialize)]
struct User {
    user_id: UserId,
}

#[derive(Deserialize)]
struct Transition {
    transition_id: u16,
    #[serde(default)]
    protocol_version: u16,
}

#[derive(Deserialize)]
struct Epoch {
    epoch: u64,
    protocol_version: u16,
}

fn read<T: DeserializeOwned>(data: Value) -> Result<T, Error> {
    Ok(serde_json::from_value(data)?)
}

pub fn parse_text(text: &str) -> Result<Received, Error> {
    let Payload { op, d, seq } = serde_json::from_str(text)?;
    let signal = match op {
        2 => Signal::Ready(read::<Ready>(d)?.assignment()),
        3 => Signal::HeartbeatRequest,
        4 => Signal::Session(read(d)?),
        5 => {
            let speaking: Speaking = read(d)?;
            Signal::Speaking {
                user: speaking.user_id,
                ssrc: speaking.ssrc,
                on: speaking.speaking != 0,
            }
        }
        6 if d.get("t").is_some_and(Value::is_u64) => Signal::HeartbeatAck,
        8 => {
            let interval = std::time::Duration::try_from_secs_f64(
                read::<Hello>(d)?.heartbeat_interval / 1_000.0,
            )
            .unwrap_or_default();
            Signal::Hello {
                interval_ms: u64::try_from(interval.as_millis()).unwrap_or(u64::MAX),
            }
        }
        9 => Signal::Resumed,
        11 => Signal::Joined(read::<Users>(d)?.user_ids),
        12 => {
            let video: Video = read(d)?;
            Signal::Video {
                user: video.user_id,
                audio: video.audio_ssrc,
                layers: video.layers(),
            }
        }
        13 => Signal::Left(read::<User>(d)?.user_id),
        14 => d
            .get("video_codec")
            .and_then(Value::as_str)
            .map_or(Signal::Other(op), |codec| {
                Signal::VideoCodec(codec.to_owned())
            }),
        21 => {
            let transition: Transition = read(d)?;
            Signal::PrepareTransition {
                id: transition.transition_id,
                version: transition.protocol_version,
            }
        }
        22 => Signal::ExecuteTransition {
            id: read::<Transition>(d)?.transition_id,
        },
        24 => {
            let epoch: Epoch = read(d)?;
            Signal::PrepareEpoch {
                epoch: epoch.epoch,
                version: epoch.protocol_version,
            }
        }
        other => Signal::Other(other),
    };
    Ok(Received {
        sequence: seq,
        signal,
    })
}

pub fn parse_binary(bytes: &[u8]) -> Result<Received, Error> {
    let Some((sequence, [op, payload @ ..])) = bytes.split_first_chunk::<2>() else {
        return Err(Error::Short(0));
    };
    let with_transition = || {
        let (id, message) = payload.split_first_chunk::<2>().ok_or(Error::Short(*op))?;
        Ok::<_, Error>((u16::from_be_bytes(*id), message.to_vec()))
    };
    let signal = match op {
        25 => Signal::ExternalSender(payload.to_vec()),
        27 => Signal::Proposals(payload.to_vec()),
        29 => {
            let (transition, message) = with_transition()?;
            Signal::Commit {
                transition,
                message,
            }
        }
        30 => {
            let (transition, message) = with_transition()?;
            Signal::Welcome {
                transition,
                message,
            }
        }
        other => Signal::Other(*other),
    };
    Ok(Received {
        sequence: Some(u16::from_be_bytes(*sequence)),
        signal,
    })
}

fn message(op: u8, data: &Value) -> String {
    json!({ "op": op, "d": data }).to_string()
}

pub fn binary(op: u8, payload: &[u8]) -> Vec<u8> {
    std::iter::once(op).chain(payload.iter().copied()).collect()
}

const fn kind(purpose: Purpose) -> &'static str {
    match purpose {
        Purpose::Call => "video",
        Purpose::Stream => "screen",
    }
}

pub fn identify(config: &Config) -> String {
    let kind = kind(config.purpose);
    message(
        0,
        &json!({
            "server_id": config.server.to_string(),
            "channel_id": config.channel,
            "user_id": config.user,
            "session_id": config.session,
            "token": config.token,
            "max_dave_protocol_version": DAVE_VERSION,
            "video": true,
            "streams": [{ "type": kind, "rid": "100", "quality": 100 }],
        }),
    )
}

pub fn resume(config: &Config, sequence: Option<u16>) -> String {
    message(
        7,
        &json!({
            "token": config.token,
            "session_id": config.session,
            "server_id": config.server.to_string(),
            "channel_id": config.channel,
            "seq_ack": acknowledged(sequence),
        }),
    )
}

pub fn heartbeat(now_ms: u64, sequence: Option<u16>) -> String {
    message(
        3,
        &json!({ "t": now_ms, "seq_ack": acknowledged(sequence) }),
    )
}

fn acknowledged(sequence: Option<u16>) -> i32 {
    sequence.map_or(-1, i32::from)
}

pub fn select_webrtc(offer: &str, connection_id: &str) -> String {
    let codec = |name: &str, kind: &str, priority: u16, payload: u8, rtx: Option<u8>| {
        json!({
            "name": name,
            "type": kind,
            "priority": priority,
            "payload_type": payload,
            "rtx_payload_type": rtx,
            "encode": payload != H264,
            "decode": true,
        })
    };
    message(
        1,
        &json!({
            "protocol": "webrtc",
            "data": offer,
            "sdp": offer,
            "codecs": [
                codec("opus", "audio", 1_000, OPUS, None),
                codec("H264", "video", 1_000, H264, Some(H264_RTX)),
                codec("VP8", "video", 2_000, VP8, Some(VP8_RTX)),
            ],
            "rtc_connection_id": connection_id,
        }),
    )
}

pub fn backend_version() -> String {
    message(16, &json!({}))
}

pub fn speaking(ssrc: u32, purpose: Purpose, on: bool) -> String {
    let flag = match purpose {
        Purpose::Call => 1,
        Purpose::Stream => 2,
    };
    message(
        5,
        &json!({ "speaking": if on { flag } else { 0 }, "delay": 0, "ssrc": ssrc }),
    )
}

pub fn camera(stream: &Assignment, purpose: Purpose, width: u32, height: u32, fps: u32) -> String {
    let rtx = stream.rtx.unwrap_or_default();
    message(
        12,
        &json!({
            "audio_ssrc": stream.audio,
            "video_ssrc": stream.video,
            "rtx_ssrc": rtx,
            "streams": [{
                "type": kind(purpose),
                "rid": stream.rid,
                "ssrc": stream.video,
                "rtx_ssrc": rtx,
                "quality": stream.quality,
                "active": true,
                "max_bitrate": MAX_VIDEO_BITRATE,
                "max_framerate": fps,
                "max_resolution": {"type": "fixed", "width": width, "height": height},
            }],
        }),
    )
}

pub fn no_camera(ssrc: u32) -> String {
    message(
        12,
        &json!({ "audio_ssrc": ssrc, "video_ssrc": 0, "rtx_ssrc": 0, "streams": [] }),
    )
}

pub fn wants(wants: &Wants) -> String {
    let mut data = json!({ "any": BEST });
    if let Some(data) = data.as_object_mut() {
        for (ssrc, quality) in &wants.quality {
            data.insert(ssrc.to_string(), json!(quality));
        }
        if !wants.pixels.is_empty() {
            data.insert("pixelCounts".to_owned(), json!(wants.pixels));
        }
    }
    message(15, &data)
}

pub fn ready_for_transition(id: u16) -> String {
    message(23, &json!({ "transition_id": id }))
}

pub fn invalid_commit(id: u16) -> String {
    message(31, &json!({ "transition_id": id }))
}

#[cfg(test)]
mod tests;
