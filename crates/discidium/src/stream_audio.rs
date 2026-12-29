use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use discidium_audio::StreamEncoder;
use discidium_core::voice::{Frame, SAMPLE_RATE};
use discidium_core::{Session, StreamStage};
use rune::media::{AudioInputConfig, AudioInputError, AudioInputState, AudioInputStream};

const CHECK_INTERVAL: Duration = Duration::from_millis(50);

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

struct Capture {
    input: AudioInputStream,
    encoder: StreamEncoder,
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.input.stop();
    }
}

impl Capture {
    fn open(
        open: impl FnOnce(AudioInputConfig) -> Result<AudioInputStream, AudioInputError>,
    ) -> Result<Self, String> {
        let encoder = StreamEncoder::new()
            .map_err(|error| format!("Could not start the system audio encoder: {error}"))?;
        let worker = thread::current();
        let config = AudioInputConfig::new(SAMPLE_RATE, 2)
            .loopback(true)
            .buffer_capacity_samples(3 * StreamEncoder::SAMPLES)
            .waker(Arc::new(move || worker.unpark()));
        let input = open(config).map_err(|error| {
            if let AudioInputError::PermissionDenied(reason) = error {
                format!("System audio access denied: {reason}")
            } else {
                format!("Could not capture system audio: {error}")
            }
        })?;
        Ok(Self { input, encoder })
    }

    fn read(&mut self, time: u32) -> Result<Option<Frame>, String> {
        match self.input.state() {
            AudioInputState::Running => {}
            AudioInputState::DeviceLost(reason) => {
                return Err(format!("System audio disconnected: {reason}"));
            }
            AudioInputState::Stopped => return Err("System audio capture stopped.".to_owned()),
            _ => return Err("System audio capture is unavailable.".to_owned()),
        }
        if self.input.available_samples() < StreamEncoder::SAMPLES {
            return Ok(None);
        }
        let mut samples = [0.0; StreamEncoder::SAMPLES];
        if self.input.try_read_samples(&mut samples) != samples.len() {
            return Ok(None);
        }
        self.encoder
            .encode(&samples, time)
            .map(Some)
            .map_err(|error| format!("Could not encode system audio: {error}"))
    }
}

impl StreamAudio {
    pub fn start(session: Session) -> Result<Self, String> {
        if !cfg!(any(target_os = "linux", windows)) {
            return Err("System audio sharing is not supported on this platform.".to_owned());
        }
        let stream = session
            .broadcast()
            .filter(|stream| !stream.stage.is_over())
            .ok_or_else(|| "Start a screen share before sharing system audio.".to_owned())?;
        let target = session.clone();
        Self::spawn(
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
        stage: impl Fn() -> Option<StreamStage> + Send + 'static,
        open: impl Fn(AudioInputConfig) -> Result<AudioInputStream, AudioInputError> + Send + 'static,
        send: impl Fn(Frame) + Send + 'static,
    ) -> Result<Self, String> {
        let state = Arc::new(Mutex::new(State::Running));
        let output = Arc::clone(&state);
        let worker = thread::Builder::new()
            .name("stream-audio".to_owned())
            .spawn(move || {
                let result = run(&output, stage, open, send);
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
    stage: impl Fn() -> Option<StreamStage>,
    open: impl Fn(AudioInputConfig) -> Result<AudioInputStream, AudioInputError>,
    send: impl Fn(Frame),
) -> Result<(), String> {
    let mut capture: Option<Capture> = None;
    let mut time = 0;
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
            capture = Some(Capture::open(&open)?);
            continue;
        };
        let Some(frame) = capture.read(time)? else {
            thread::park_timeout(CHECK_INTERVAL);
            continue;
        };
        time = time.wrapping_add(SAMPLE_RATE / 50);
        let state = state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.running() && stage() == Some(StreamStage::Live) {
            send(frame);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
