use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[cfg(any(windows, target_os = "linux"))]
mod apps;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as apps;

pub fn apps() -> Result<Vec<App>, String> {
    apps::apps()
}

pub fn window_pid(number: u32) -> Option<u32> {
    #[cfg(any(windows, target_os = "macos"))]
    return apps::window_pid(number);
    #[cfg(target_os = "linux")]
    {
        let _ = number;
        None
    }
}

use discidium_audio::{Engine, MediaFeed, StreamEncoder};
use discidium_core::voice::{Frame, SAMPLE_RATE};
use discidium_core::{Session, StreamStage};
use rune::media::{
    AudioInputConfig, AudioInputError, AudioInputState, AudioInputStream, AudioOutputDevice,
};

const CHECK_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub pid: u32,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Playback {
    Default,
    Device(AudioOutputDevice),
    Include(Vec<App>),
    Exclude(Vec<App>),
}

pub struct StreamAudio {
    state: Arc<Mutex<State>>,
    worker: JoinHandle<()>,
}

enum State {
    Running,
    Stopped,
    Failed(String),
}

impl State {
    fn running(&self) -> bool {
        matches!(self, Self::Running)
    }
}

enum Input {
    Output(AudioInputStream),
    Apps {
        external: Option<Box<apps::Capture>>,
        media: Option<MediaFeed>,
    },
}

impl Drop for Input {
    fn drop(&mut self) {
        if let Self::Output(input) = self {
            input.stop();
        }
    }
}

struct Capture {
    input: Input,
    encoder: StreamEncoder,
    next: Instant,
}

impl Capture {
    fn open(
        playback: &Playback,
        engine: Option<&Engine>,
        open: impl FnOnce(AudioInputConfig) -> Result<AudioInputStream, AudioInputError>,
    ) -> Result<Self, String> {
        let encoder = StreamEncoder::new()
            .map_err(|error| format!("Could not start the system audio encoder: {error}"))?;
        let next = Instant::now();
        if matches!(playback, Playback::Include(_) | Playback::Exclude(_)) {
            let external =
                if cfg!(test) || matches!(playback, Playback::Include(apps) if apps.is_empty()) {
                    None
                } else {
                    Some(Box::new(apps::Capture::open(playback)?))
                };
            return Ok(Self {
                input: Input::Apps {
                    external,
                    media: engine.map(Engine::share_media),
                },
                encoder,
                next: Instant::now(),
            });
        }
        let worker = thread::current();
        let mut config = AudioInputConfig::new(SAMPLE_RATE, 2)
            .loopback(true)
            .buffer_capacity_samples(3 * StreamEncoder::SAMPLES)
            .waker(Arc::new(move || worker.unpark()));
        if let Playback::Device(device) = playback {
            let mut id = device.id.clone();
            if cfg!(target_os = "linux") {
                id.push_str(".monitor");
            }
            config = config.device_id(id);
        }
        let input = open(config).map_err(|error| {
            if let AudioInputError::PermissionDenied(reason) = error {
                format!("System audio access denied: {reason}")
            } else {
                format!("Could not capture system audio: {error}")
            }
        })?;
        Ok(Self {
            input: Input::Output(input),
            encoder,
            next,
        })
    }

    fn wait(&self) -> Duration {
        match &self.input {
            Input::Output(_) => CHECK_INTERVAL,
            Input::Apps { .. } => self.next.saturating_duration_since(Instant::now()),
        }
    }

    fn read(&mut self, time: u32) -> Result<Option<Frame>, String> {
        let mut samples = [0.0; StreamEncoder::SAMPLES];
        match &mut self.input {
            Input::Output(input) => {
                match input.state() {
                    AudioInputState::Running => {}
                    AudioInputState::DeviceLost(reason) => {
                        return Err(format!("System audio disconnected: {reason}"));
                    }
                    AudioInputState::Stopped => {
                        return Err("System audio capture stopped.".to_owned());
                    }
                    _ => return Err("System audio capture is unavailable.".to_owned()),
                }
                if input.available_samples() < samples.len()
                    || input.try_read_samples(&mut samples) != samples.len()
                {
                    return Ok(None);
                }
            }
            Input::Apps { external, media } => {
                let now = Instant::now();
                if now < self.next {
                    return Ok(None);
                }
                self.next = (self.next + Duration::from_millis(20)).max(now);
                let apps = match external {
                    Some(input) => input.read(&mut samples)?,
                    None => false,
                };
                let playing = media.as_mut().is_some_and(|feed| feed.mix(&mut samples));
                if !apps && !playing {
                    return Ok(None);
                }
            }
        }
        self.encoder
            .encode(&samples, time)
            .map(Some)
            .map_err(|error| format!("Could not encode system audio: {error}"))
    }
}

impl StreamAudio {
    pub fn start(
        session: Session,
        clock: Arc<AtomicU32>,
        playback: Playback,
        media: Option<Engine>,
    ) -> Result<Self, String> {
        if let Playback::Include(apps) = &playback
            && ((apps.is_empty() && media.is_none())
                || apps
                    .iter()
                    .any(|app| app.pid == 0 || app.pid == std::process::id()))
        {
            return Err("Choose an app to share.".into());
        }
        let stream = session
            .broadcast()
            .filter(|stream| !stream.stage.is_over())
            .ok_or_else(|| "Start a screen share before sharing system audio.".to_owned())?;
        let target = session.clone();
        Self::spawn(
            clock,
            playback,
            media,
            move || {
                session
                    .broadcast()
                    .filter(|current| {
                        current.channel == stream.channel && current.owner == stream.owner
                    })
                    .map(|current| current.stage)
            },
            #[cfg(not(test))]
            AudioInputStream::open,
            #[cfg(test)]
            |config| AudioInputStream::open_synthetic(config).map(|(input, _)| input),
            move |frame| {
                let _ = target.send_stream_audio(frame);
            },
        )
    }

    fn spawn(
        clock: Arc<AtomicU32>,
        playback: Playback,
        media: Option<Engine>,
        stage: impl Fn() -> Option<StreamStage> + Send + 'static,
        open: impl Fn(AudioInputConfig) -> Result<AudioInputStream, AudioInputError> + Send + 'static,
        send: impl Fn(Frame) + Send + 'static,
    ) -> Result<Self, String> {
        let state = Arc::new(Mutex::new(State::Running));
        let output = Arc::clone(&state);
        let worker = thread::Builder::new()
            .name("stream-audio".to_owned())
            .spawn(move || {
                let result = run(
                    &output,
                    &clock,
                    &playback,
                    media.as_ref(),
                    stage,
                    open,
                    send,
                );
                *output.lock().unwrap_or_else(PoisonError::into_inner) = match result {
                    Ok(()) => State::Stopped,
                    Err(reason) => State::Failed(reason),
                };
            })
            .map_err(|error| format!("Could not start system audio: {error}"))?;
        Ok(Self { state, worker })
    }

    pub fn problem(&self) -> Option<String> {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        match &*state {
            State::Failed(reason) => Some(reason.clone()),
            State::Running if self.worker.is_finished() => {
                Some("System audio capture failed.".to_owned())
            }
            State::Running | State::Stopped => None,
        }
    }
}

impl Drop for StreamAudio {
    fn drop(&mut self) {
        *self.state.lock().unwrap_or_else(PoisonError::into_inner) = State::Stopped;
        self.worker.thread().unpark();
    }
}

fn run(
    state: &Mutex<State>,
    clock: &AtomicU32,
    playback: &Playback,
    media: Option<&Engine>,
    stage: impl Fn() -> Option<StreamStage>,
    open: impl Fn(AudioInputConfig) -> Result<AudioInputStream, AudioInputError>,
    send: impl Fn(Frame),
) -> Result<(), String> {
    let mut capture: Option<Capture> = None;
    while state
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .running()
    {
        let Some(current) = stage().filter(|stage| !stage.is_over()) else {
            break;
        };
        if current != StreamStage::Live {
            capture = None;
            thread::park_timeout(CHECK_INTERVAL);
            continue;
        }
        let Some(capture) = &mut capture else {
            capture = Some(Capture::open(playback, media, &open)?);
            continue;
        };
        let Some(frame) = capture.read(clock.load(Ordering::Relaxed))? else {
            thread::park_timeout(capture.wait());
            continue;
        };
        let state = state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.running() && stage() == Some(StreamStage::Live) {
            clock.fetch_add(SAMPLE_RATE / 50, Ordering::Relaxed);
            send(frame);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
