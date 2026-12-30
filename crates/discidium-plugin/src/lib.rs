mod about;
pub mod music;
mod ui;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use discidium_core::model::{ChannelId, MessageId, UserId};
use discidium_core::{ClientEvent, Middleware};
use serde::Serialize;

pub use about::{About, Choice, Kind, Reach, Setting, Values};
pub use ui::{Face, Node, Piece, Reaction, Slot, Tone};

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct Author {
    pub id: UserId,
    pub name: String,
    pub bot: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct Message {
    pub id: MessageId,
    pub channel: ChannelId,
    pub text: String,
    pub author: Author,
    pub own: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Moment {
    pub unix_ms: u64,
    pub idle_for: Duration,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Redraw,
    Insert(String),
    Copy(String),
    Notice(String),
    SendPresence,
    RestoreStatus,
    LoadReactors {
        channel: ChannelId,
        messages: Vec<MessageId>,
    },
    Failed(String),
    Stopped(String),
}

#[derive(Clone)]
pub struct Host {
    ask: Arc<dyn Fn(Ask) + Send + Sync>,
}

impl Host {
    pub fn new(ask: impl Fn(Ask) + Send + Sync + 'static) -> Self {
        Self { ask: Arc::new(ask) }
    }

    pub fn ask(&self, ask: Ask) {
        (self.ask)(ask);
    }
}

pub trait Plugin: Middleware {
    fn about(&self) -> &About;

    fn start(&self, host: Host, values: &Values);

    fn stop(&self);

    fn configure(&self, values: &Values);

    fn event(&self, _event: &ClientEvent) {}

    fn heard(&self, _message: &Message) {}

    fn tick(&self, _moment: &Moment) -> Option<Duration> {
        None
    }

    fn compose(&self, _text: &mut String) {}

    fn on_screen(&self, _channel: ChannelId, _reacted: &BTreeSet<MessageId>) {}

    fn draw(&self, _slot: &Slot<'_>) -> Option<Piece> {
        None
    }

    fn player(&self) -> Option<&dyn music::Controller> {
        None
    }

    fn press(&self, _button: &str) {}

    fn sets_status(&self) -> bool {
        false
    }

    fn silences_notifications(&self) -> bool {
        false
    }
}
