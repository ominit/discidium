use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use discidium_core::{Session, StreamStage};
use discidium_video::{Encoder, Quality};
use rune::NativeSurface;

use crate::capture_pixels;
use crate::state::Wake;

use super::Kind;

const KEYFRAME: Duration = Duration::from_secs(2);

pub(super) struct Sender {
    open: Arc<Mutex<bool>>,
    errors: mpsc::Receiver<String>,
}

impl Sender {
    pub(super) fn start(
        session: Session,
        kind: Kind,
        surface: NativeSurface,
        quality: Quality,
        wake: Wake,
    ) -> Result<Self, String> {
        let (tx, errors) = mpsc::channel();
        let open = Arc::new(Mutex::new(true));
        let active = Arc::clone(&open);
        thread::Builder::new()
            .name("encode-video".into())
            .spawn(move || {
                if let Err(error) = run(&session, kind, &surface, quality, &active) {
                    let _ = tx.send(error);
                    wake();
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self { open, errors })
    }

    pub(super) fn problem(&self) -> Option<String> {
        match self.errors.try_recv() {
            Ok(problem) => Some(problem),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some("The video encoder stopped.".into()),
        }
    }
}

impl Drop for Sender {
    fn drop(&mut self) {
        *self.open.lock().unwrap_or_else(PoisonError::into_inner) = false;
    }
}

fn run(
    session: &Session,
    kind: Kind,
    surface: &NativeSurface,
    quality: Quality,
    open: &Mutex<bool>,
) -> Result<(), String> {
    let (mut encoder, interval) = match kind {
        Kind::Camera => (Encoder::default(), Duration::from_millis(66)),
        Kind::Screen => (
            Encoder::screen(quality),
            Duration::from_secs(1) / quality.frame_rate.fps(),
        ),
    };
    let started = Instant::now();
    let mut last = None;
    let mut waiting = None;
    let mut refresh = started;
    let screen = kind == Kind::Screen;
    while *open.lock().unwrap_or_else(PoisonError::into_inner) {
        let at = Instant::now();
        if screen
            && !session
                .broadcast()
                .is_some_and(|stream| stream.stage == StreamStage::Live)
        {
            waiting = None;
            thread::sleep(interval);
            continue;
        }
        if !session.video_available(screen) {
            if at.duration_since(*waiting.get_or_insert(at)) >= Duration::from_secs(5) {
                return Err(
                    "This call did not negotiate a video format Discidium can send.".into(),
                );
            }
            refresh = at;
            thread::sleep(interval);
            continue;
        }
        waiting = None;
        let force = at >= refresh;
        if let Some((id, picture)) =
            capture_pixels::latest(surface, if force { None } else { last })?
        {
            last = Some(id);
            let ticks = at.duration_since(started).as_micros() * 9 / 100;
            let time = u32::try_from(ticks & u128::from(u32::MAX)).unwrap_or_default();
            if let Some(frame) = encoder
                .encode(&picture, time, force)
                .map_err(|e| e.to_string())?
            {
                let key = frame.keyframe;
                let active = open.lock().unwrap_or_else(PoisonError::into_inner);
                if !*active {
                    break;
                }
                let sent = session.send_video(screen, frame);
                drop(active);
                if !sent {
                    refresh = at;
                } else if key {
                    refresh = at + KEYFRAME;
                }
            }
        }
        thread::sleep(interval.saturating_sub(at.elapsed()));
    }
    Ok(())
}
