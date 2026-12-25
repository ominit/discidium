use std::sync::Weak;

use discidium_audio::{Playback, Progress};
use tokio::task::AbortHandle;

use super::downloads::fetch;
use super::*;

pub const SPEEDS: [u16; 3] = [100, 150, 200];
const LARGEST: u64 = 100 * 1024 * 1024;

pub enum Download {
    Done(Vec<u8>),
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Playable {
    pub message: MessageId,
    pub index: usize,
    pub url: String,
    pub name: String,
}

struct Kept {
    url: String,
    bytes: Weak<[u8]>,
}

pub struct Listening {
    pub what: Playable,
    channel: ChannelId,
    pub playing: bool,
    pub at: f64,
    pub length: Option<f64>,
    pub problem: Option<String>,
    bytes: Option<Arc<[u8]>>,
    download: Option<AbortHandle>,
}

impl Listening {
    pub fn is_loading(&self) -> bool {
        self.playing && self.bytes.is_none()
    }

    pub fn is(&self, message: MessageId, index: usize) -> bool {
        self.what.message == message && self.what.index == index
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        if let Some(download) = &self.download {
            download.abort();
        }
    }
}

pub struct Desk {
    pub now: Option<Listening>,
    pub speed: u16,
    pub volume_open: Option<(MessageId, usize)>,
    kept: Option<Kept>,
}

impl Default for Desk {
    fn default() -> Self {
        Self {
            now: None,
            speed: 100,
            volume_open: None,
            kept: None,
        }
    }
}

impl State {
    pub fn toggle_playing(&mut self, what: Playable) {
        if !self
            .listening
            .now
            .as_ref()
            .is_some_and(|now| now.is(what.message, what.index))
            && !self.choose_sound(what, 0.0)
        {
            return;
        }
        let playing = self.listening.now.as_ref().is_some_and(|now| now.playing);
        if playing {
            self.pause_sound();
        } else {
            self.play_sound();
        }
    }

    fn choose_sound(&mut self, what: Playable, at: f64) -> bool {
        let Some(channel) = self.client().and_then(|client| client.channel) else {
            return false;
        };
        self.stop_listening();
        let bytes = self
            .listening
            .kept
            .as_ref()
            .filter(|kept| kept.url == what.url)
            .and_then(|kept| kept.bytes.upgrade());
        self.listening.now = Some(Listening {
            what,
            channel,
            playing: false,
            at,
            length: None,
            problem: None,
            bytes,
            download: None,
        });
        true
    }

    fn play_sound(&mut self) {
        let Some(now) = &mut self.listening.now else {
            return;
        };
        now.playing = true;
        now.problem = None;
        if now.bytes.is_some() {
            self.start_playing();
            return;
        }
        let url = now.what.url.clone();
        let Some(transport) = self.downloader(&url) else {
            self.sound_loaded(
                &url,
                Download::Failed("it can't be downloaded here".to_owned()),
            );
            return;
        };
        let (inbox, wake) = (self.inbox_tx.clone(), Arc::clone(&self.backend.wake));
        let task = self.backend.runtime.spawn(async move {
            let download = match fetch(&transport, &url, Some(LARGEST)).await {
                Ok(bytes) => Download::Done(bytes),
                Err(error) => Download::Failed(error),
            };
            let _ = inbox.send(Inbox::Sound { url, download });
            wake();
        });
        if let Some(now) = &mut self.listening.now {
            now.download = Some(task.abort_handle());
        }
    }

    pub(super) fn sound_loaded(&mut self, url: &str, download: Download) {
        let Some(now) = self
            .listening
            .now
            .as_mut()
            .filter(|now| now.what.url == url)
        else {
            return;
        };
        now.download = None;
        match download {
            Download::Done(bytes) => {
                let bytes: Arc<[u8]> = bytes.into();
                self.listening.kept = Some(Kept {
                    url: url.to_owned(),
                    bytes: Arc::downgrade(&bytes),
                });
                now.bytes = Some(bytes);
                if now.playing {
                    self.start_playing();
                }
            }
            Download::Failed(error) => {
                now.playing = false;
                now.problem = Some(error);
            }
        }
    }

    fn start_playing(&mut self) {
        self.start_engine();
        self.refresh_audio();
        let speed = self.listening.speed;
        if let Some(now) = &self.listening.now
            && let Some(bytes) = &now.bytes
            && let Some(engine) = &self.voice.engine
        {
            engine.play(Playback {
                bytes: Arc::clone(bytes),
                name: now.what.name.clone(),
                from: now.at,
                speed,
            });
        }
    }

    fn pause_sound(&mut self) {
        if let Some(now) = &mut self.listening.now {
            now.playing = false;
        }
        self.quiet_engine();
    }

    fn quiet_engine(&mut self) {
        if let Some(engine) = &self.voice.engine {
            engine.stop_playing();
        }
        self.stop_engine_if_unused();
    }

    pub(super) fn stop_listening(&mut self) {
        if self.listening.now.take().is_some_and(|now| now.playing) {
            self.quiet_engine();
        }
    }

    pub fn seek_sound(&mut self, what: &Playable, seconds: f64) {
        let known = self
            .listening
            .now
            .as_ref()
            .is_some_and(|now| now.is(what.message, what.index));
        if !known && !self.choose_sound(what.clone(), seconds) {
            return;
        }
        let Some(now) = &mut self.listening.now else {
            return;
        };
        now.at = seconds;
        if now.playing
            && now.bytes.is_some()
            && let Some(engine) = &self.voice.engine
        {
            engine.seek(seconds);
        }
    }

    pub fn show_file_volume(&mut self, of: Option<(MessageId, usize)>) {
        self.listening.volume_open = of;
    }

    pub fn set_file_volume(&mut self, percent: u16) {
        self.change_settings(|settings| settings.voice.file_volume = percent);
    }

    pub fn cycle_speed(&mut self) {
        let next = SPEEDS.iter().find(|speed| **speed > self.listening.speed);
        self.listening.speed = next.copied().unwrap_or(SPEEDS[0]);
        if let Some(engine) = &self.voice.engine {
            engine.set_speed(self.listening.speed);
        }
    }

    pub(super) fn sound_progress(&mut self, progress: Progress) {
        let Some(now) = self.listening.now.as_mut().filter(|now| now.playing) else {
            return;
        };
        match progress {
            Progress::Length(length) => now.length = length,
            Progress::At(at) => now.at = at,
            Progress::End => {
                now.at = 0.0;
                self.pause_sound();
            }
            Progress::Failed(error) => {
                now.problem = Some(error);
                self.pause_sound();
            }
        }
    }

    pub(super) fn follow_listening(&mut self) {
        let here = self.client().and_then(|client| client.channel);
        if self
            .listening
            .now
            .as_ref()
            .is_some_and(|now| Some(now.channel) != here)
        {
            self.stop_listening();
        }
    }
}
