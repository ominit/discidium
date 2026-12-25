use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TryRecvError, channel, sync_channel};
use std::thread;

use crate::stretch::Stretch;
use crate::track::Track;
use crate::{BLOCK, RATE};

const QUEUED: usize = 10;

#[derive(Clone)]
pub struct Playback {
    pub bytes: Arc<[u8]>,
    pub name: String,
    pub from: f64,
    pub speed: u16,
}

impl std::fmt::Debug for Playback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Playback")
            .field("name", &self.name)
            .field("bytes", &self.bytes.len())
            .field("from", &self.from)
            .field("speed", &self.speed)
            .finish()
    }
}

enum Order {
    Seek(f64),
    Speed(u16),
}

enum Made {
    Length(Option<f64>),
    Block {
        turn: u32,
        at: f64,
        frames: Vec<[f32; 2]>,
    },
    End {
        turn: u32,
    },
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    Length(Option<f64>),
    At(f64),
    End,
    Failed(String),
}

pub struct Player {
    orders: Sender<Order>,
    made: Receiver<Made>,
    turn: Arc<AtomicU32>,
}

impl Player {
    pub fn start(source: Playback) -> std::io::Result<Self> {
        let (orders, received) = channel();
        let (send, made) = sync_channel(QUEUED);
        let turn = Arc::new(AtomicU32::new(0));
        let current = Arc::clone(&turn);
        thread::Builder::new()
            .name("audio-file".to_owned())
            .spawn(move || {
                if let Err(error) = produce(source, &received, &send, &current) {
                    let _ = send.send(Made::Failed(error.to_string()));
                }
            })?;
        Ok(Self { orders, made, turn })
    }

    pub fn seek(&self, seconds: f64) {
        self.turn.fetch_add(1, Ordering::Relaxed);
        let _ = self.orders.send(Order::Seek(seconds));
    }

    pub fn set_speed(&self, percent: u16) {
        let _ = self.orders.send(Order::Speed(percent));
    }

    pub fn mix(&self, mixed: &mut [f32; BLOCK * 2], volume: f32, mut tell: impl FnMut(Progress)) {
        loop {
            let current = self.turn.load(Ordering::Relaxed);
            match self.made.try_recv() {
                Ok(Made::Length(length)) => tell(Progress::Length(length)),
                Ok(Made::Block { turn, at, frames }) if turn == current => {
                    for (total, sample) in mixed.iter_mut().zip(frames.as_flattened()) {
                        *total = sample.mul_add(volume, *total);
                    }
                    tell(Progress::At(at));
                    return;
                }
                Ok(Made::End { turn }) if turn == current => {
                    tell(Progress::End);
                    return;
                }
                Ok(Made::Block { .. } | Made::End { .. }) => {}
                Ok(Made::Failed(error)) => {
                    tell(Progress::Failed(error));
                    return;
                }
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => return,
            }
        }
    }
}

fn produce(
    source: Playback,
    orders: &Receiver<Order>,
    made: &SyncSender<Made>,
    current: &AtomicU32,
) -> Result<(), crate::track::Error> {
    let mut track = Track::open(source.bytes, &source.name)?;
    if made.send(Made::Length(track.length)).is_err() {
        return Ok(());
    }
    if source.from > 0.0 {
        track.seek(source.from)?;
    }
    let mut stretch = Stretch::new(source.speed);
    let mut turn = 0;
    let mut read_to = source.from;
    let mut ended = false;
    loop {
        let order = if ended && stretch.waiting() == 0 {
            if made.send(Made::End { turn }).is_err() {
                return Ok(());
            }
            match orders.recv() {
                Ok(order) => Some(order),
                Err(_closed) => return Ok(()),
            }
        } else {
            match orders.try_recv() {
                Ok(order) => Some(order),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        };
        match order {
            Some(Order::Seek(seconds)) => {
                turn += 1;
                if turn != current.load(Ordering::Relaxed) {
                    continue;
                }
                track.seek(seconds)?;
                stretch.clear();
                read_to = seconds;
                ended = false;
            }
            Some(Order::Speed(percent)) => stretch.set(percent),
            None => {}
        }
        match stretch.pull(ended) {
            Some(frames) => {
                let at = read_to - stretch.waiting() as f64 / f64::from(RATE);
                for frames in frames.chunks(BLOCK) {
                    let block = Made::Block {
                        turn,
                        at: at.max(0.0),
                        frames: frames.to_vec(),
                    };
                    if made.send(block).is_err() {
                        return Ok(());
                    }
                }
            }
            None if ended => {}
            None => match track.next_sound()? {
                Some(sound) => {
                    read_to = sound.at + sound.frames.len() as f64 / f64::from(RATE);
                    stretch.push(&sound.frames);
                }
                None => ended = true,
            },
        }
    }
}

#[cfg(test)]
mod tests;
