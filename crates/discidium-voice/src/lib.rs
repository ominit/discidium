mod connection;
mod dave;
mod peer;
mod signal;

use discidium_model::{ChannelId, UserId};
use discidium_net::Transport;
use tokio::runtime::Handle;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::JoinHandle;

pub const SAMPLE_RATE: u32 = 48_000;
pub const SILENCE: [u8; 3] = [0xF8, 0xFF, 0xFE];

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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub opus: Vec<u8>,
    pub time: u32,
    pub level: i8,
    pub voice: bool,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VoiceEvent {
    Status(Status),
    Heard(Heard),
    Left(UserId),
    Ping(u32),
    PrivacyCode(Option<String>),
    Lost { code: Option<u16>, reason: String },
}

pub struct Voice {
    frames: UnboundedSender<Frame>,
    task: JoinHandle<()>,
}

impl Voice {
    pub fn connect(runtime: &Handle, config: Config) -> (Self, UnboundedReceiver<VoiceEvent>) {
        let (frames, outgoing) = unbounded_channel();
        let (events, received) = unbounded_channel();
        let task = runtime.spawn(connection::run(config, outgoing, events));
        (Self { frames, task }, received)
    }

    pub fn sender(&self) -> UnboundedSender<Frame> {
        self.frames.clone()
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[cfg(test)]
mod tests;
