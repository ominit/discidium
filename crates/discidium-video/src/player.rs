use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use discidium_voice::Encoded;
use tracing::{debug, warn};

use crate::Picture;
use crate::decode::Decoder;

const MOST_WAITING: usize = 16;
const LATE: usize = 3;
const SLOWEST: Duration = Duration::from_millis(100);

#[derive(Default)]
struct Queue {
    frames: VecDeque<Encoded>,
    lost: bool,
    closed: bool,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    ready: Condvar,
}

type Stuck = Arc<dyn Fn() + Send + Sync>;

pub struct Player {
    shared: Arc<Shared>,
    stuck: Stuck,
}

impl Player {
    pub fn start(
        show: impl FnMut(Picture) + Send + 'static,
        stuck: impl Fn() + Send + Sync + 'static,
    ) -> std::io::Result<Self> {
        let shared = Arc::<Shared>::default();
        let stuck: Stuck = Arc::new(stuck);
        let (work, complain) = (Arc::clone(&shared), Arc::clone(&stuck));
        thread::Builder::new()
            .name("video".to_owned())
            .spawn(move || run(&work, show, &complain))?;
        Ok(Self { shared, stuck })
    }

    pub fn push(&self, frame: Encoded) {
        let mut queue = self.shared.lock();
        if frame.keyframe {
            queue.frames.clear();
            queue.lost = false;
        } else if queue.lost {
            return;
        } else if queue.frames.len() >= MOST_WAITING {
            queue.frames.clear();
            queue.lost = true;
            drop(queue);
            debug!("video is arriving faster than it can be decoded");
            (self.stuck)();
            return;
        }
        queue.frames.push_back(frame);
        drop(queue);
        self.shared.ready.notify_one();
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let mut queue = self.shared.lock();
        queue.closed = true;
        queue.frames.clear();
        drop(queue);
        self.shared.ready.notify_one();
    }
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn next(&self) -> Option<(Encoded, usize)> {
        let mut queue = self
            .ready
            .wait_while(self.lock(), |queue| {
                queue.frames.is_empty() && !queue.closed
            })
            .unwrap_or_else(PoisonError::into_inner);
        let frame = queue.frames.pop_front()?;
        Some((frame, queue.frames.len()))
    }

    fn give_up(&self) {
        let mut queue = self.lock();
        let ahead = queue.frames.iter().position(|frame| frame.keyframe);
        match ahead {
            Some(keyframe) => {
                queue.frames.drain(..keyframe);
            }
            None => {
                queue.frames.clear();
                queue.lost = true;
            }
        }
    }
}

fn run(shared: &Shared, mut show: impl FnMut(Picture), stuck: &Stuck) {
    let mut decoder = Decoder::default();
    let mut shown = Instant::now();
    while let Some((frame, waiting)) = shared.next() {
        let decoded = catch_unwind(AssertUnwindSafe(|| decoder.decode(&frame, waiting > 0)));
        let failed = match decoded {
            Ok(Ok(Some(picture))) => {
                if waiting < LATE || shown.elapsed() >= SLOWEST {
                    shown = Instant::now();
                    show(picture);
                }
                false
            }
            Ok(Ok(None)) => false,
            Ok(Err(error)) => {
                debug!(%error, "video frame not decoded");
                true
            }
            Err(_) => {
                warn!("the video decoder crashed");
                true
            }
        };
        if failed {
            decoder = Decoder::default();
            shared.give_up();
            stuck();
        }
    }
}

#[cfg(test)]
mod tests;
