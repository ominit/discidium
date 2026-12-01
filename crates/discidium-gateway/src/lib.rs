mod connection;
mod inflate;
mod limiter;

use std::sync::Arc;
use std::time::Duration;

pub use connection::run;
use discidium_model::gateway::{Command, Event, Identify};
use discidium_model::traffic::Tap;
pub use inflate::{InflateError, Inflater};
use tokio::sync::mpsc;

#[derive(Clone)]
pub struct Config {
    pub url: String,
    pub version: u8,
    pub compress: bool,
    pub identify: Identify,
    pub tap: Option<Arc<dyn Tap>>,
    pub max_backoff: Duration,
}

impl Config {
    pub fn new(url: impl Into<String>, version: u8, identify: Identify) -> Self {
        Self {
            url: url.into(),
            version,
            compress: true,
            identify,
            tap: None,
            max_backoff: Duration::from_mins(1),
        }
    }
}

#[derive(Debug)]
pub enum GatewayEvent {
    Dispatch { seq: u64, event: Event },
    Disconnected { reason: String, resumable: bool },
    Fatal { code: u16, reason: String },
}

#[derive(Clone)]
pub struct Gateway {
    commands: mpsc::UnboundedSender<Command>,
}

impl Gateway {
    pub fn spawn(config: Config) -> (Self, mpsc::UnboundedReceiver<GatewayEvent>) {
        let _already_installed = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let (commands, command_rx) = mpsc::unbounded_channel();
        let (events, event_rx) = mpsc::unbounded_channel();
        tokio::spawn(run(config, command_rx, events));
        (Self { commands }, event_rx)
    }

    pub fn send(&self, command: Command) -> Result<(), Closed> {
        self.commands.send(command).map_err(|_unsent| Closed)
    }
}

#[derive(Debug, thiserror::Error)]
#[error("the gateway task has stopped")]
pub struct Closed;
