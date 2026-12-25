use std::num::NonZeroU16;
use std::time::Duration;

use axum::extract::ws::Message;
use davey::{Codec, DaveSession, MediaType, ProposalsOperationType};
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::time::{Interval, MissedTickBehavior, interval};
use tracing::debug;

use super::card::Card;
use super::h264::Encoder;
use super::{ClientId, Incoming, Mailbox, VideoCodec};

const FRAME: Duration = Duration::from_millis(66);
const VERSION: NonZeroU16 = NonZeroU16::MIN;

#[derive(Clone, Debug)]
pub enum Order {
    Show { columns: usize, rows: usize },
    Pause,
    Stop,
    Frame { codec: VideoCodec, data: Vec<u8> },
    Sound(Vec<u8>),
    Keyframe,
    Leave,
}

pub struct Outgoing {
    pub codec: VideoCodec,
    pub data: Vec<u8>,
}

pub struct FakeCamera {
    pub(super) orders: UnboundedSender<Order>,
}

impl Drop for FakeCamera {
    fn drop(&mut self) {
        self.order(Order::Leave);
    }
}

impl FakeCamera {
    fn order(&self, order: Order) {
        let _ = self.orders.send(order);
    }

    pub fn show(&self, columns: usize, rows: usize) {
        self.order(Order::Show { columns, rows });
    }

    pub fn pause(&self) {
        self.order(Order::Pause);
    }

    pub fn stop(&self) {
        self.order(Order::Stop);
    }

    pub fn send(&self, codec: VideoCodec, data: Vec<u8>) {
        self.order(Order::Frame { codec, data });
    }

    pub fn play(&self, opus: Vec<u8>) {
        self.order(Order::Sound(opus));
    }
}

pub struct Robot {
    pub id: ClientId,
    pub user: u64,
    pub group: u64,
    pub mailbox: Mailbox,
}

struct Studio {
    size: Option<(usize, usize)>,
    tick: u16,
    encoder: Encoder,
    keyframe: bool,
    clock: Interval,
}

impl Robot {
    fn tell(&self, incoming: Incoming) {
        let _ = self.mailbox.send((self.id, incoming));
    }

    pub async fn run(
        self,
        mut messages: UnboundedReceiver<Message>,
        mut orders: UnboundedReceiver<Order>,
    ) {
        let Ok(mut dave) = DaveSession::new(VERSION, self.user, self.group, None) else {
            return;
        };
        let mut clock = interval(FRAME);
        clock.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut studio = Studio {
            size: None,
            tick: 0,
            encoder: Encoder::default(),
            keyframe: true,
            clock,
        };
        loop {
            tokio::select! {
                message = messages.recv() => {
                    let Some(message) = message else { break };
                    if let Err(error) = self.answer(&mut dave, message) {
                        debug!(%error, "fake camera could not follow the encryption");
                    }
                }
                order = orders.recv() => {
                    let Some(order) = order.filter(|order| !matches!(order, Order::Leave)) else {
                        break;
                    };
                    self.obey(&mut dave, &mut studio, order);
                }
                _ = studio.clock.tick(), if studio.size.is_some() && dave.can_encrypt() => {
                    self.film(&mut dave, &mut studio);
                }
            }
        }
        self.tell(Incoming::Closed);
    }

    fn film(&self, dave: &mut DaveSession, studio: &mut Studio) {
        let Some((columns, rows)) = studio.size else {
            return;
        };
        studio.tick = studio.tick.wrapping_add(1);
        let card = Card::draw(columns, rows, studio.tick);
        let (_, data) = studio
            .encoder
            .encode(card, std::mem::take(&mut studio.keyframe));
        self.send(dave, VideoCodec::H264, &data);
    }

    fn send(&self, dave: &mut DaveSession, codec: VideoCodec, data: &[u8]) {
        let kind = match codec {
            VideoCodec::H264 => Codec::H264,
            VideoCodec::Vp8 => Codec::VP8,
        };
        if let Ok(data) = dave.encrypt(MediaType::VIDEO, kind, data) {
            let data = data.into_owned();
            self.tell(Incoming::Video(Outgoing { codec, data }));
        }
    }

    fn obey(&self, dave: &mut DaveSession, studio: &mut Studio, order: Order) {
        match order {
            Order::Show { columns, rows } => {
                studio.size = Some((columns, rows));
                studio.keyframe = true;
                self.tell(Incoming::Camera(Some(true)));
            }
            Order::Pause => {
                studio.size = None;
                self.tell(Incoming::Camera(Some(false)));
            }
            Order::Stop => {
                studio.size = None;
                self.tell(Incoming::Camera(None));
            }
            Order::Frame { codec, data } => {
                self.tell(Incoming::Camera(Some(true)));
                self.send(dave, codec, &data);
            }
            Order::Sound(opus) => {
                if let Ok(opus) = dave.encrypt_opus(&opus) {
                    self.tell(Incoming::Sound(opus.into_owned()));
                }
            }
            Order::Keyframe => studio.keyframe = true,
            Order::Leave => {}
        }
    }

    fn answer(&self, dave: &mut DaveSession, message: Message) -> Result<(), String> {
        match message {
            Message::Text(text) => {
                let message: Value = serde_json::from_str(&text).unwrap_or_default();
                let transition = message
                    .pointer("/d/transition_id")
                    .and_then(Value::as_u64)
                    .and_then(|id| u16::try_from(id).ok());
                if let (Some(22), Some(id)) =
                    (message.get("op").and_then(Value::as_u64), transition)
                {
                    dave.execute_transition(id).map_err(|e| e.to_string())?;
                }
                Ok(())
            }
            Message::Binary(bytes) => match bytes.get(2..).and_then(<[u8]>::split_first) {
                Some((op, payload)) => self.encryption(dave, *op, payload),
                None => Ok(()),
            },
            Message::Ping(_) | Message::Pong(_) | Message::Close(_) => Ok(()),
        }
    }

    fn encryption(&self, dave: &mut DaveSession, op: u8, payload: &[u8]) -> Result<(), String> {
        let numbered = || {
            let (id, message) = payload.split_first_chunk::<2>().ok_or("too short")?;
            Ok::<_, String>((u16::from_be_bytes(*id), message))
        };
        match op {
            25 => {
                dave.set_external_sender(payload)
                    .map_err(|e| e.to_string())?;
                let package = dave.create_key_package().map_err(|e| e.to_string())?;
                self.tell(Incoming::Binary([&[26][..], &package].concat()));
            }
            27 => {
                let (kind, proposals) = payload.split_first().ok_or("too short")?;
                let kind = if *kind == 0 {
                    ProposalsOperationType::APPEND
                } else {
                    ProposalsOperationType::REVOKE
                };
                let answer = dave
                    .process_proposals(kind, proposals, None)
                    .map_err(|e| e.to_string())?;
                if let Some(answer) = answer {
                    let mut message = vec![28];
                    message.extend(answer.commit);
                    message.extend(answer.welcome.unwrap_or_default());
                    self.tell(Incoming::Binary(message));
                }
            }
            29 => {
                let (id, message) = numbered()?;
                if dave.process_commit(message).map_err(|e| e.to_string())? {
                    self.prepared(dave, id)?;
                }
            }
            30 => {
                let (id, message) = numbered()?;
                dave.process_welcome(message, None)
                    .map_err(|e| e.to_string())?;
                self.prepared(dave, id)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn prepared(&self, dave: &mut DaveSession, transition: u16) -> Result<(), String> {
        dave.prepare_transition(transition, VERSION.get())
            .map_err(|e| e.to_string())?;
        if transition != 0 {
            self.tell(Incoming::Text(
                json!({ "op": 23, "d": { "transition_id": transition } }),
            ));
        }
        Ok(())
    }
}
