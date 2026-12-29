mod attention;
mod connection;
mod inflate;
mod limiter;

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

pub use attention::{AppSession, Attention, AttentionFeed};
pub use connection::run;
use discidium_model::gateway::{Command, Event, Identify};
use discidium_model::traffic::Tap;
use discidium_net::Transport;
pub use inflate::{InflateError, Inflater};
use tokio::sync::mpsc;

#[derive(Clone)]
pub struct Config {
    pub url: String,
    pub version: u8,
    pub compress: bool,
    pub identify: Identify,
    pub tap: Option<Arc<dyn Tap>>,
    pub transport: Transport,
    pub attention: Option<AttentionFeed>,
    pub max_backoff: Duration,
    pub goodbye: Option<mpsc::Sender<Infallible>>,
}

impl Config {
    pub fn new(
        url: impl Into<String>,
        version: u8,
        identify: Identify,
        transport: Transport,
    ) -> Self {
        Self {
            url: url.into(),
            version,
            compress: true,
            identify,
            tap: None,
            transport,
            attention: None,
            max_backoff: Duration::from_mins(1),
            goodbye: None,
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
        Self::spawn_when(std::future::ready(Some(config)))
    }

    pub fn spawn_when(
        config: impl Future<Output = Option<Config>> + Send + 'static,
    ) -> (Self, mpsc::UnboundedReceiver<GatewayEvent>) {
        let (commands, command_rx) = mpsc::unbounded_channel();
        let (events, event_rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            if let Some(config) = config.await
                && !command_rx.is_closed()
            {
                run(config, command_rx, events).await;
            }
        });
        (Self { commands }, event_rx)
    }

    pub fn send(&self, command: Command) -> Result<(), Closed> {
        self.commands.send(command).map_err(|_unsent| Closed)
    }
}

#[derive(Debug, thiserror::Error)]
#[error("the gateway task has stopped")]
pub struct Closed;

#[derive(Clone)]
pub struct WeakGateway {
    commands: mpsc::WeakUnboundedSender<Command>,
}

impl Gateway {
    pub fn downgrade(&self) -> WeakGateway {
        WeakGateway {
            commands: self.commands.downgrade(),
        }
    }
}

impl WeakGateway {
    pub fn send(&self, command: Command) -> Result<(), Closed> {
        self.commands
            .upgrade()
            .and_then(|commands| commands.send(command).ok())
            .ok_or(Closed)
    }
}
