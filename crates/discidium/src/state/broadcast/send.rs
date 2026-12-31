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

enum Command {
    Run,
    Update(NativeSurface, Quality),
    Stop,
}

pub(super) struct Sender {
    command: Arc<Mutex<Command>>,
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
        let command = Arc::new(Mutex::new(Command::Run));
        let control = Arc::clone(&command);
        thread::Builder::new()
            .name("encode-video".into())
            .spawn(move || {
                if let Err(error) = run(&session, kind, surface, quality, &control) {
                    let _ = tx.send(error);
                    wake();
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self { command, errors })
    }

    pub(super) fn update(&self, surface: NativeSurface, quality: Quality) {
        *self.command.lock().unwrap_or_else(PoisonError::into_inner) =
            Command::Update(surface, quality);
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
        *self.command.lock().unwrap_or_else(PoisonError::into_inner) = Command::Stop;
    }
}

fn encoder_for(kind: Kind, quality: Quality) -> (Encoder, Duration) {
    match kind {
        Kind::Camera => (Encoder::default(), Duration::from_millis(66)),
        Kind::Screen => (
            Encoder::screen(quality),
            Duration::from_secs(1) / quality.frame_rate.fps(),
        ),
    }
}

fn run(
    session: &Session,
    kind: Kind,
    mut surface: NativeSurface,
    quality: Quality,
    command: &Mutex<Command>,
) -> Result<(), String> {
    let (mut encoder, mut interval) = encoder_for(kind, quality);
    let started = Instant::now();
    let mut last = None;
    let mut waiting = None;
    let mut refresh = started;
    let screen = kind == Kind::Screen;
    loop {
        let next = std::mem::replace(
            &mut *command.lock().unwrap_or_else(PoisonError::into_inner),
            Command::Run,
        );
        match next {
            Command::Run => {}
            Command::Update(source, quality) => {
                surface = source;
                (encoder, interval) = encoder_for(kind, quality);
                last = None;
                refresh = started;
            }
            Command::Stop => return Ok(()),
        }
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
        let capture = capture_pixels::latest(&surface, if force { None } else { last });
        let frame = capture.and_then(|capture| {
            let Some((id, picture)) = capture else {
                return Ok(None);
            };
            last = Some(id);
            let ticks = at.duration_since(started).as_micros() * 9 / 100;
            let time = u32::try_from(ticks & u128::from(u32::MAX)).unwrap_or_default();
            encoder
                .encode(&picture, time, force)
                .map_err(|e| e.to_string())
        });
        let active = command.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*active, Command::Run)
            && let Some(frame) = frame?
        {
            let key = frame.keyframe;
            if !session.send_video(screen, frame) {
                refresh = at;
            } else if key {
                refresh = at + KEYFRAME;
            }
        }
        drop(active);
        thread::sleep(interval.saturating_sub(at.elapsed()));
    }
}
