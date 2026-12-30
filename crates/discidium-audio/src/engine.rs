use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use discidium_model::UserId;
use discidium_voice::{Frame, Heard};
use opus::SoftClip;
use sonora::config::{
    AdaptiveDigital, EchoCanceller, GainController2, HighPassFilter, NoiseSuppression,
    NoiseSuppressionLevel,
};
use sonora::{AudioProcessing, Config, StreamConfig};
use tokio::sync::mpsc::UnboundedSender;
use tracing::warn;

use crate::chime::{Chime, Playing};
use crate::device::{Error, Input, Output};
use crate::microphone::{Gate, Microphone, decibels};
use crate::player::{Playback, Player, Progress};
use crate::recorder::{Recorder, Recording};
use crate::rehearsal::Rehearsal;
use crate::ring::{Ring, Ringing};
use crate::speaker::Speaker;
use crate::{BLOCK, MediaFeed, RATE};

const TICK: Duration = Duration::from_millis(4);
const RETRY: Duration = Duration::from_secs(5);
const METER: Duration = Duration::from_millis(50);
const SUPPRESSED_DECIBELS: f32 = 18.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Source {
    Voice(UserId),
    Stream(UserId),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub input: Option<String>,
    pub output: Option<String>,
    pub input_volume: f32,
    pub output_volume: f32,
    pub threshold: Option<f32>,
    pub push_to_talk: Option<bool>,
    pub echo_cancellation: bool,
    pub noise_suppression: bool,
    pub automatic_gain: bool,
    pub muted: bool,
    pub deafened: bool,
    pub volumes: BTreeMap<UserId, f32>,
    pub stream_volumes: BTreeMap<UserId, f32>,
    pub file_volume: f32,
    pub bitrate: i32,
    pub testing: bool,
    pub listen: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            input: None,
            output: None,
            input_volume: 1.0,
            output_volume: 1.0,
            threshold: None,
            push_to_talk: None,
            echo_cancellation: true,
            noise_suppression: true,
            automatic_gain: true,
            muted: false,
            deafened: false,
            volumes: BTreeMap::new(),
            stream_volumes: BTreeMap::new(),
            file_volume: 1.0,
            bitrate: 64_000,
            testing: false,
            listen: true,
        }
    }
}

impl Settings {
    fn gate(&self) -> Gate {
        if self.muted || self.deafened || self.testing || !self.listen {
            return Gate::Closed;
        }
        match self.push_to_talk {
            None => Gate::Activity,
            Some(false) => Gate::Closed,
            Some(true) => Gate::Held,
        }
    }

    fn volume(&self, source: Source) -> f32 {
        let known = match source {
            Source::Voice(user) => self.volumes.get(&user),
            Source::Stream(user) => self.stream_volumes.get(&user),
        };
        known.copied().unwrap_or(1.0)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AudioEvent {
    Talking { user: Option<UserId>, on: bool },
    Level { decibels: f32, would_send: bool },
    InputFailed(String),
    InputRecovered,
    OutputFailed(String),
    OutputRecovered,
    Playing(Progress),
    Recording { seconds: f64, level: u8 },
    Recorded(Recording),
}

enum Command {
    Send(UnboundedSender<Frame>),
    Hear(Source, Heard),
    Leave(Source),
    Set(Box<Settings>),
    Chime(Chime),
    Ring(Option<Ring>),
    Play(Playback),
    ShareMedia(rtrb::Producer<f32>),
    Seek(f64),
    Speed(u16),
    StopPlaying,
    Record,
    StopRecording { keep: bool },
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
        self.tell(Command::Hear(Source::Voice(heard.user), heard));
    }

    pub fn leave(&self, user: UserId) {
        self.tell(Command::Leave(Source::Voice(user)));
    }

    pub fn hear_stream(&self, heard: Heard) {
        self.tell(Command::Hear(Source::Stream(heard.user), heard));
    }

    pub fn leave_stream(&self, user: UserId) {
        self.tell(Command::Leave(Source::Stream(user)));
    }

    pub fn set(&self, settings: Settings) {
        self.tell(Command::Set(Box::new(settings)));
    }

    pub fn chime(&self, chime: Chime) {
        self.tell(Command::Chime(chime));
    }

    pub fn ring(&self, ring: Option<Ring>) {
        self.tell(Command::Ring(ring));
    }

    pub fn share_media(&self) -> MediaFeed {
        let (send, feed) = MediaFeed::new();
        self.tell(Command::ShareMedia(send));
        feed
    }

    pub fn play(&self, source: Playback) {
        self.tell(Command::Play(source));
    }

    pub fn seek(&self, seconds: f64) {
        self.tell(Command::Seek(seconds));
    }

    pub fn set_speed(&self, percent: u16) {
        self.tell(Command::Speed(percent));
    }

    pub fn stop_playing(&self) {
        self.tell(Command::StopPlaying);
    }

    pub fn record(&self) {
        self.tell(Command::Record);
    }

    pub fn stop_recording(&self, keep: bool) {
        self.tell(Command::StopRecording { keep });
    }
}

struct Port<T> {
    device: Option<T>,
    retry: Instant,
    error: Option<String>,
}

impl<T> Port<T> {
    fn new() -> Self {
        Self {
            device: None,
            retry: Instant::now(),
            error: None,
        }
    }

    fn close(&mut self) {
        self.device = None;
        self.retry = Instant::now();
    }

    fn check(
        &mut self,
        is_broken: impl Fn(&T) -> bool,
        open: impl FnOnce() -> Result<T, Error>,
        failed: fn(String) -> AudioEvent,
        recovered: AudioEvent,
    ) -> Option<AudioEvent> {
        if self.device.as_ref().is_some_and(is_broken) {
            self.device = None;
        }
        if self.device.is_some() || Instant::now() < self.retry {
            return None;
        }
        self.retry = Instant::now() + RETRY;
        match open() {
            Ok(device) => {
                self.device = Some(device);
                self.error.take().map(|_| recovered)
            }
            Err(error) => {
                let error = error.to_string();
                if self.error.as_ref() == Some(&error) {
                    return None;
                }
                self.error = Some(error.clone());
                Some(failed(error))
            }
        }
    }
}

type Notify = Box<dyn Fn(AudioEvent) + Send>;

struct Worker {
    settings: Settings,
    notify: Notify,
    frames: Option<UnboundedSender<Frame>>,
    processing: AudioProcessing,
    reset_processing: bool,
    microphone: Microphone,
    speakers: BTreeMap<Source, (Speaker, bool)>,
    chimes: Vec<Playing>,
    ringing: Option<Ringing>,
    player: Option<Player>,
    share: Option<rtrb::Producer<f32>>,
    recorder: Option<Recorder>,
    rehearsal: Option<Rehearsal>,
    clip: SoftClip,
    input: Port<Input>,
    output: Port<Output>,
    talking: bool,
    metered: Instant,
    told: Instant,
}

fn processing(settings: &Settings) -> AudioProcessing {
    AudioProcessing::builder()
        .config(steps(settings))
        .capture_config(StreamConfig::new(RATE, 1))
        .render_config(StreamConfig::new(RATE, 1))
        .build()
}

fn steps(settings: &Settings) -> Config {
    let mut gain = AdaptiveDigital::default();
    if settings.testing {
        gain.initial_gain_db = 0.0;
    }
    if !settings.noise_suppression {
        gain.max_output_noise_level_dbfs += SUPPRESSED_DECIBELS;
    }
    Config {
        high_pass_filter: Some(HighPassFilter::default()),
        echo_canceller: settings.echo_cancellation.then(EchoCanceller::default),
        noise_suppression: settings.noise_suppression.then(|| NoiseSuppression {
            level: NoiseSuppressionLevel::High,
            ..NoiseSuppression::default()
        }),
        gain_controller2: settings.automatic_gain.then(|| GainController2 {
            adaptive_digital: Some(gain),
            ..GainController2::default()
        }),
        ..Config::default()
    }
}

impl Worker {
    fn new(settings: Settings, notify: Notify) -> opus::Result<Self> {
        Ok(Self {
            processing: processing(&settings),
            reset_processing: false,
            rehearsal: settings
                .testing
                .then(|| Rehearsal::new(processing(&settings))),
            microphone: Microphone::new(settings.bitrate, settings.gate())?,
            settings,
            notify,
            frames: None,
            speakers: BTreeMap::new(),
            chimes: Vec::new(),
            ringing: None,
            player: None,
            share: None,
            recorder: None,
            clip: SoftClip::new(opus::Channels::Stereo),
            input: Port::new(),
            output: Port::new(),
            talking: false,
            metered: Instant::now(),
            told: Instant::now(),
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
            self.record(commands);
        }
    }

    fn obey(&mut self, command: Command) {
        match command {
            Command::Send(frames) => {
                if self
                    .frames
                    .as_ref()
                    .is_none_or(|old| !old.same_channel(&frames))
                {
                    self.disconnect();
                    self.frames = Some(frames);
                }
            }
            Command::Hear(source, heard) => self.hear(source, heard),
            Command::Leave(source) => {
                if self.speakers.remove(&source).is_some_and(|(_, on)| on)
                    && let Source::Voice(user) = source
                {
                    (self.notify)(AudioEvent::Talking {
                        user: Some(user),
                        on: false,
                    });
                }
            }
            Command::Set(settings) => self.apply(*settings),
            Command::Chime(chime) => self.chimes.push(Playing::new(chime)),
            Command::Ring(ring) => {
                if self.ringing.as_ref().map(|ringing| ringing.ring) != ring {
                    self.ringing = ring.map(Ringing::new);
                }
            }
            Command::ShareMedia(send) => self.share = Some(send),
            Command::Play(source) => match Player::start(source) {
                Ok(player) => self.player = Some(player),
                Err(error) => {
                    let failed = Progress::Failed(error.to_string());
                    (self.notify)(AudioEvent::Playing(failed));
                }
            },
            Command::Seek(seconds) => {
                if let Some(player) = &self.player {
                    player.seek(seconds);
                }
            }
            Command::Speed(percent) => {
                if let Some(player) = &self.player {
                    player.set_speed(percent);
                }
            }
            Command::StopPlaying => self.player = None,
            Command::Record => match Recorder::new() {
                Ok(recorder) => self.recorder = Some(recorder),
                Err(error) => (self.notify)(AudioEvent::InputFailed(error.to_string())),
            },
            Command::StopRecording { keep } => {
                if let Some(recorder) = self.recorder.take()
                    && keep
                {
                    (self.notify)(AudioEvent::Recorded(recorder.finish()));
                }
            }
        }
    }

    fn apply(&mut self, settings: Settings) {
        if settings.input != self.settings.input || !settings.listen {
            self.input.close();
        }
        if settings.output != self.settings.output {
            self.output.close();
        }
        if settings.bitrate != self.settings.bitrate {
            self.microphone.set_bitrate(settings.bitrate);
        }
        self.rehearse(&settings);
        let gate = settings.gate();
        if gate != self.settings.gate() {
            self.microphone.set_gate(gate);
            self.update_talking();
            if gate != Gate::Closed {
                if let Some(input) = &mut self.input.device {
                    input.mark();
                }
                self.reset_processing = !self.settings.testing || gate == Gate::Held;
            }
        }
        self.processing.apply_config(steps(&settings));
        self.settings = settings;
    }

    fn rehearse(&mut self, settings: &Settings) {
        if !settings.testing {
            if let Some(rehearsal) = self.rehearsal.take() {
                self.processing = rehearsal.finish();
            }
        } else if self.rehearsal.is_none() {
            let call = std::mem::replace(&mut self.processing, processing(settings));
            self.rehearsal = Some(Rehearsal::new(call));
        }
    }

    fn disconnect(&mut self) {
        self.frames = None;
        self.speakers.retain(|source, (_, talking)| {
            let Source::Voice(user) = source else {
                return true;
            };
            if *talking {
                (self.notify)(AudioEvent::Talking {
                    user: Some(*user),
                    on: false,
                });
            }
            false
        });
    }

    fn hear(&mut self, source: Source, heard: Heard) {
        let speaker = match self.speakers.entry(source) {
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
        if self.settings.listen
            && let Some(event) = self.input.check(
                Input::is_broken,
                || Input::open(self.settings.input.as_deref()),
                AudioEvent::InputFailed,
                AudioEvent::InputRecovered,
            )
        {
            (self.notify)(event);
        }
        if let Some(event) = self.output.check(
            Output::is_broken,
            || Output::open(self.settings.output.as_deref()),
            AudioEvent::OutputFailed,
            AudioEvent::OutputRecovered,
        ) {
            (self.notify)(event);
        }
    }

    fn play(&mut self) {
        if self.frames.as_ref().is_some_and(UnboundedSender::is_closed) {
            self.disconnect();
        }
        while self.output.device.as_ref().is_some_and(Output::wants_more) {
            let block = self.speak();
            if let Some(output) = &mut self.output.device {
                output.put(&block);
            }
        }
    }

    fn speak(&mut self) -> [f32; BLOCK * 2] {
        let mut block = self.mix();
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
        if let Some(rehearsal) = &mut self.rehearsal {
            rehearsal.mix(&mut block, self.settings.output_volume);
        }
        block
    }

    fn media(&mut self) -> [f32; BLOCK * 2] {
        let mut mixed = [0.0; BLOCK * 2];
        if let Some(player) = &self.player {
            player.mix(&mut mixed, self.settings.file_volume, |progress| {
                if matches!(progress, Progress::At(_)) {
                    if self.told.elapsed() < METER {
                        return;
                    }
                    self.told = Instant::now();
                }
                (self.notify)(AudioEvent::Playing(progress));
            });
        }
        if let Some(send) = &mut self.share {
            if send.is_abandoned() {
                self.share = None;
            } else {
                let _ = send.push_entire_slice(&mixed);
            }
        }
        mixed
    }

    fn mix(&mut self) -> [f32; BLOCK * 2] {
        let mut mixed = self.media();
        for (source, (speaker, was_talking)) in &mut self.speakers {
            let heard = speaker.pull();
            let talking = speaker.is_talking();
            if talking != *was_talking {
                *was_talking = talking;
                if let Source::Voice(user) = source {
                    (self.notify)(AudioEvent::Talking {
                        user: Some(*user),
                        on: talking,
                    });
                }
            }
            let volume = self.settings.volume(*source);
            if let Some(heard) = heard
                && !self.settings.deafened
                && self.rehearsal.is_none()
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
        if let Some(ringing) = &mut self.ringing {
            ringing.mix(&mut mixed);
        }
        self.clip.apply(&mut mixed);
        mixed
    }

    fn record(&mut self, commands: &Receiver<Command>) {
        while let Some(block) = self.input.device.as_mut().and_then(Input::take) {
            while let Ok(command) = commands.try_recv() {
                self.obey(command);
            }
            if self
                .input
                .device
                .as_ref()
                .is_some_and(|input| input.current(&block))
            {
                self.capture(&block.samples);
            } else if self.recorder.is_some() {
                let clean = self.clean(&block.samples);
                self.add_recording(&clean);
                self.reset_processing = true;
            }
        }
    }

    fn clean(&mut self, block: &[f32; BLOCK]) -> [f32; BLOCK] {
        let mut clean = [0.0; BLOCK];
        if let Err(error) = self
            .processing
            .process_capture_f32(&[block], &mut [&mut clean])
        {
            warn!(?error, "microphone audio not processed");
            clean = *block;
        }
        for sample in &mut clean {
            *sample *= self.settings.input_volume;
        }
        clean
    }

    fn add_recording(&mut self, clean: &[f32; BLOCK]) {
        if let Some(recorder) = &mut self.recorder
            && let Some(level) = recorder.add(clean)
        {
            (self.notify)(AudioEvent::Recording {
                seconds: recorder.seconds(),
                level,
            });
        }
    }

    fn capture(&mut self, block: &[f32; BLOCK]) {
        if std::mem::take(&mut self.reset_processing) {
            self.processing = processing(&self.settings);
        }
        let clean = if self.settings.gate() == Gate::Closed
            && self.rehearsal.is_none()
            && self.recorder.is_none()
        {
            [0.0; BLOCK]
        } else {
            self.clean(block)
        };
        self.add_recording(&clean);
        if let Some(rehearsal) = &mut self.rehearsal {
            rehearsal.add(block, &clean, self.settings.threshold);
            if self.metered.elapsed() >= METER {
                self.metered = Instant::now();
                (self.notify)(AudioEvent::Level {
                    decibels: decibels(&clean),
                    would_send: rehearsal.would_send(),
                });
            }
        }
        let frames = self.frames.as_ref();
        self.microphone
            .process(&clean, self.settings.threshold, |frame| {
                if let Some(frames) = frames {
                    let _ = frames.send(frame);
                }
            });
        self.update_talking();
    }

    fn update_talking(&mut self) {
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

#[cfg(test)]
mod tests;
