use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use discidium_model::UserId;
use discidium_voice::{Frame, Heard};
use opus::SoftClip;
use sonora::config::{EchoCanceller, GainController2, HighPassFilter, NoiseSuppression};
use sonora::{AudioProcessing, Config, StreamConfig};
use tokio::sync::mpsc::UnboundedSender;
use tracing::warn;

use crate::chime::{Chime, Playing};
use crate::device::{Error, Input, Output};
use crate::microphone::{Gate, Microphone, decibels};
use crate::speaker::Speaker;
use crate::{BLOCK, RATE};

const TICK: Duration = Duration::from_millis(4);
const RETRY: Duration = Duration::from_secs(5);
const METER: Duration = Duration::from_millis(50);

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub input: Option<String>,
    pub output: Option<String>,
    pub input_volume: f32,
    pub output_volume: f32,
    pub threshold: Option<f32>,
    pub echo_cancellation: bool,
    pub noise_suppression: bool,
    pub automatic_gain: bool,
    pub muted: bool,
    pub deafened: bool,
    pub volumes: BTreeMap<UserId, f32>,
    pub bitrate: i32,
    pub meter: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            input: None,
            output: None,
            input_volume: 1.0,
            output_volume: 1.0,
            threshold: None,
            echo_cancellation: true,
            noise_suppression: true,
            automatic_gain: true,
            muted: false,
            deafened: false,
            volumes: BTreeMap::new(),
            bitrate: 64_000,
            meter: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AudioEvent {
    Talking { user: Option<UserId>, on: bool },
    Level(f32),
    InputFailed(String),
    OutputFailed(String),
}

enum Command {
    Send(UnboundedSender<Frame>),
    Hear(Heard),
    Leave(UserId),
    Set(Box<Settings>),
    Chime(Chime),
}

#[derive(Clone)]
pub struct Engine {
    commands: Sender<Command>,
}

impl Engine {
    pub fn start(
        settings: Settings,
        notify: impl Fn(AudioEvent) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (commands, received) = channel();
        thread::Builder::new()
            .name("audio".to_owned())
            .spawn(move || {
                if let Err(error) =
                    Worker::new(settings, Box::new(notify)).map(|worker| worker.run(&received))
                {
                    warn!(%error, "audio could not start");
                }
            })?;
        Ok(Self { commands })
    }

    fn tell(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    pub fn send_to(&self, frames: UnboundedSender<Frame>) {
        self.tell(Command::Send(frames));
    }

    pub fn hear(&self, heard: Heard) {
        self.tell(Command::Hear(heard));
    }

    pub fn leave(&self, user: UserId) {
        self.tell(Command::Leave(user));
    }

    pub fn set(&self, settings: Settings) {
        self.tell(Command::Set(Box::new(settings)));
    }

    pub fn chime(&self, chime: Chime) {
        self.tell(Command::Chime(chime));
    }
}

struct Port<T> {
    device: Option<T>,
    retry: Instant,
}

impl<T> Port<T> {
    fn new() -> Self {
        Self {
            device: None,
            retry: Instant::now(),
        }
    }

    fn close(&mut self) {
        *self = Self::new();
    }

    fn check(
        &mut self,
        is_broken: impl Fn(&T) -> bool,
        open: impl FnOnce() -> Result<T, Error>,
    ) -> Result<(), Error> {
        if self.device.as_ref().is_some_and(is_broken) {
            self.device = None;
        }
        if self.device.is_some() || Instant::now() < self.retry {
            return Ok(());
        }
        self.retry = Instant::now() + RETRY;
        self.device = Some(open()?);
        Ok(())
    }
}

type Notify = Box<dyn Fn(AudioEvent) + Send>;

struct Worker {
    settings: Settings,
    notify: Notify,
    frames: Option<UnboundedSender<Frame>>,
    processing: AudioProcessing,
    microphone: Microphone,
    speakers: BTreeMap<UserId, (Speaker, bool)>,
    chimes: Vec<Playing>,
    clip: SoftClip,
    input: Port<Input>,
    output: Port<Output>,
    talking: bool,
    input_error: Option<String>,
    output_error: Option<String>,
    metered: Instant,
}

fn processing(settings: &Settings) -> Config {
    Config {
        high_pass_filter: Some(HighPassFilter::default()),
        echo_canceller: settings.echo_cancellation.then(EchoCanceller::default),
        noise_suppression: settings.noise_suppression.then(NoiseSuppression::default),
        gain_controller2: settings.automatic_gain.then(|| GainController2 {
            adaptive_digital: Some(Default::default()),
            ..GainController2::default()
        }),
        ..Config::default()
    }
}

impl Worker {
    fn new(settings: Settings, notify: Notify) -> opus::Result<Self> {
        Ok(Self {
            processing: AudioProcessing::builder()
                .config(processing(&settings))
                .capture_config(StreamConfig::new(RATE, 1))
                .render_config(StreamConfig::new(RATE, 1))
                .build(),
            microphone: Microphone::new(settings.bitrate)?,
            settings,
            notify,
            frames: None,
            speakers: BTreeMap::new(),
            chimes: Vec::new(),
            clip: SoftClip::new(opus::Channels::Stereo),
            input: Port::new(),
            output: Port::new(),
            talking: false,
            input_error: None,
            output_error: None,
            metered: Instant::now(),
        })
    }

    fn run(mut self, commands: &Receiver<Command>) {
        loop {
            match commands.recv_timeout(TICK) {
                Ok(command) => self.obey(command),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            while let Ok(command) = commands.try_recv() {
                self.obey(command);
            }
            self.check_devices();
            self.play();
            self.record();
        }
    }

    fn obey(&mut self, command: Command) {
        match command {
            Command::Send(frames) => self.frames = Some(frames),
            Command::Hear(heard) => self.hear(heard),
            Command::Leave(user) => {
                if self.speakers.remove(&user).is_some_and(|(_, on)| on) {
                    (self.notify)(AudioEvent::Talking {
                        user: Some(user),
                        on: false,
                    });
                }
            }
            Command::Set(settings) => self.apply(*settings),
            Command::Chime(chime) => self.chimes.push(Playing::new(chime)),
        }
    }

    fn apply(&mut self, settings: Settings) {
        if settings.input != self.settings.input {
            self.input.close();
        }
        if settings.output != self.settings.output {
            self.output.close();
        }
        if settings.bitrate != self.settings.bitrate {
            self.microphone.set_bitrate(settings.bitrate);
        }
        self.processing.apply_config(processing(&settings));
        self.settings = settings;
    }

    fn hear(&mut self, heard: Heard) {
        let user = heard.user;
        let speaker = match self.speakers.entry(user) {
            std::collections::btree_map::Entry::Occupied(known) => known.into_mut(),
            std::collections::btree_map::Entry::Vacant(new) => match Speaker::new() {
                Ok(speaker) => new.insert((speaker, false)),
                Err(error) => {
                    warn!(%error, "no decoder for someone in the call");
                    return;
                }
            },
        };
        speaker.0.push(heard.sequence, heard.opus);
    }

    fn check_devices(&mut self) {
        let id = self.settings.input.as_deref();
        let result = self.input.check(Input::is_broken, || Input::open(id));
        let error = result.err().map(|error| error.to_string());
        if error.is_some() && error != self.input_error {
            (self.notify)(AudioEvent::InputFailed(error.clone().unwrap_or_default()));
        }
        if error.is_some() || self.input.device.is_some() {
            self.input_error = error;
        }
        let id = self.settings.output.as_deref();
        let result = self.output.check(Output::is_broken, || Output::open(id));
        let error = result.err().map(|error| error.to_string());
        if error.is_some() && error != self.output_error {
            (self.notify)(AudioEvent::OutputFailed(error.clone().unwrap_or_default()));
        }
        if error.is_some() || self.output.device.is_some() {
            self.output_error = error;
        }
    }

    fn play(&mut self) {
        while self.output.device.as_ref().is_some_and(Output::wants_more) {
            let block = self.mix();
            let mono: Vec<f32> = block
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| pair.iter().sum::<f32>() / 2.0)
                .collect();
            let mut unused = [0.0; BLOCK];
            if let Err(error) = self
                .processing
                .process_render_f32(&[&mono], &mut [&mut unused])
            {
                warn!(?error, "echo reference not processed");
            }
            if let Some(output) = &mut self.output.device {
                output.put(&block);
            }
        }
    }

    fn mix(&mut self) -> [f32; BLOCK * 2] {
        let mut mixed = [0.0; BLOCK * 2];
        for (user, (speaker, was_talking)) in &mut self.speakers {
            let heard = speaker.pull();
            let talking = speaker.is_talking();
            if talking != *was_talking {
                *was_talking = talking;
                (self.notify)(AudioEvent::Talking {
                    user: Some(*user),
                    on: talking,
                });
            }
            let volume = self.settings.volumes.get(user).copied().unwrap_or(1.0);
            if let Some(heard) = heard
                && !self.settings.deafened
            {
                for (total, sample) in mixed.iter_mut().zip(heard) {
                    *total = sample.mul_add(volume, *total);
                }
            }
        }
        for sample in &mut mixed {
            *sample *= self.settings.output_volume;
        }
        self.chimes.retain_mut(|chime| chime.mix(&mut mixed));
        self.clip.apply(&mut mixed);
        mixed
    }

    fn record(&mut self) {
        let gate = Gate {
            muted: self.settings.muted || self.settings.deafened,
            threshold: self.settings.threshold,
        };
        while let Some(block) = self.input.device.as_mut().and_then(Input::take) {
            let mut clean = [0.0; BLOCK];
            if let Err(error) = self
                .processing
                .process_capture_f32(&[&block], &mut [&mut clean])
            {
                warn!(?error, "microphone audio not processed");
                clean = block;
            }
            for sample in &mut clean {
                *sample *= self.settings.input_volume;
            }
            if self.settings.meter && self.metered.elapsed() >= METER {
                self.metered = Instant::now();
                (self.notify)(AudioEvent::Level(decibels(&clean)));
            }
            let frames = self.frames.as_ref();
            self.microphone.process(&clean, &gate, |frame| {
                if let Some(frames) = frames {
                    let _ = frames.send(frame);
                }
            });
            let talking = self.microphone.is_open();
            if talking != self.talking {
                self.talking = talking;
                (self.notify)(AudioEvent::Talking {
                    user: None,
                    on: talking,
                });
            }
        }
    }
}
