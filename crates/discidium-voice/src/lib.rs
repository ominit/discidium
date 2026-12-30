mod connection;
mod dave;
mod outgoing;
mod peer;
mod signal;
mod video;

use std::sync::Arc;

use discidium_model::{ChannelId, UserId};
use discidium_net::Transport;
use tokio::runtime::Handle;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::JoinHandle;

pub use video::{Ask, Camera, Codec, Encoded, Turn};

pub const SAMPLE_RATE: u32 = 48_000;
pub const MAX_VIDEO_BITRATE: u32 = 2_000_000;
pub const SILENCE: [u8; 3] = [0xF8, 0xFF, 0xFE];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Call,
    Stream,
}

#[derive(Clone)]
pub struct Config {
    pub transport: Transport,
    pub url: String,
    pub server: u64,
    pub channel: ChannelId,
    pub user: UserId,
    pub session: String,
    pub token: String,
    pub connection_id: String,
    pub purpose: Purpose,
    pub video: bool,
}

impl Config {
    const fn group(&self) -> u64 {
        match self.purpose {
            Purpose::Call => self.channel.get(),
            Purpose::Stream => self.server.saturating_sub(1),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub opus: Vec<u8>,
    pub time: u32,
    pub level: i8,
    pub voice: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub time: u32,
    pub keyframe: bool,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heard {
    pub user: UserId,
    pub sequence: u64,
    pub time: u64,
    pub level: Option<i8>,
    pub opus: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Connecting,
    Authenticating,
    OpeningMedia,
    Connected,
    Reconnecting,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stats {
    pub at: std::time::Instant,
    pub ping_ms: u32,
    pub average_ms: u32,
    pub responses: u64,
    pub outbound_loss: Option<f32>,
    pub sent: u64,
    pub received: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum VoiceEvent {
    Status(Status),
    Heard(Heard),
    Seen(Encoded),
    Camera { user: UserId, camera: Camera },
    Left(UserId),
    Stats(Stats),
    PrivacyCode(Option<String>),
    Lost { code: Option<u16>, reason: String },
}

pub struct Voice {
    frames: UnboundedSender<Frame>,
    asks: UnboundedSender<Ask>,
    video: Arc<outgoing::Outgoing>,
    task: JoinHandle<()>,
}

impl Voice {
    pub fn connect(runtime: &Handle, config: Config) -> (Self, UnboundedReceiver<VoiceEvent>) {
        let (frames, outgoing) = unbounded_channel();
        let (asks, asked) = unbounded_channel();
        let (events, received) = unbounded_channel();
        let inputs = connection::Inputs {
            frames: outgoing,
            asks: asked,
        };
        let video = Arc::default();
        let task = runtime.spawn(connection::run(config, inputs, Arc::clone(&video), events));
        (
            Self {
                frames,
                asks,
                video,
                task,
            },
            received,
        )
    }

    pub fn sender(&self) -> UnboundedSender<Frame> {
        self.frames.clone()
    }

    pub fn video_available(&self) -> bool {
        self.video.is_available()
    }

    pub fn send_video(&self, frame: VideoFrame) -> bool {
        self.video.send(frame)
    }

    pub fn stop_video(&self) {
        self.video.stop();
    }

    pub fn ask(&self, ask: Ask) {
        let _ = self.asks.send(ask);
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[cfg(test)]
mod tests;
