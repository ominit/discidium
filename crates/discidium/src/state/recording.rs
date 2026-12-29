use std::path::Path;
use std::sync::mpsc::RecvTimeoutError;

use discidium_audio::Recording;
use discidium_core::{FileSource, Outgoing, OutgoingFile, VOICE_FILE, VoiceClip};

use super::*;
use crate::unsent::{SavedFile, SavedRecording};

const LONGEST: f64 = 20.0 * 60.0;
const FINISH_WITHIN: Duration = Duration::from_secs(1);
pub const SHOWN_LEVELS: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    Continue,
    Keep,
    Send,
}

struct Recorded {
    file: OutgoingFile,
    clip: VoiceClip,
}

pub struct VoiceNote {
    pub channel: ChannelId,
    pub seconds: f64,
    pub levels: Vec<u8>,
    next: Next,
    done: Option<Recorded>,
}

impl VoiceNote {
    pub fn is_running(&self) -> bool {
        self.next == Next::Continue && self.done.is_none()
    }

    pub fn is_sending(&self) -> bool {
        self.next == Next::Send
    }

    pub(super) fn source(&self) -> Option<&FileSource> {
        Some(&self.done.as_ref()?.file.source)
    }

    pub(super) fn save(&self, folder: &Path) -> Option<SavedRecording> {
        let Recorded { file, clip } = self.done.as_ref()?;
        Some(SavedRecording {
            channel: self.channel,
            levels: self.levels.clone(),
            clip: clip.clone(),
            file: SavedFile::of(file, folder),
        })
    }

    pub(super) fn restore(saved: SavedRecording, folder: &Path) -> Self {
        Self {
            channel: saved.channel,
            seconds: saved.clip.seconds,
            levels: saved.levels,
            next: Next::Keep,
            done: Some(Recorded {
                file: saved.file.open(folder),
                clip: saved.clip,
            }),
        }
    }
}

impl State {
    pub fn start_recording(&mut self) {
        let Some(client) = self.client() else {
            return;
        };
        let Some(channel) = client.channel else {
            return;
        };
        if client.voice_note.is_some() {
            self.notify_problem(
                "You already have a voice message waiting in another channel.".to_owned(),
            );
            return;
        }
        self.stop_listening();
        if let Some(client) = self.client_mut() {
            client.voice_note = Some(VoiceNote {
                channel,
                seconds: 0.0,
                levels: Vec::new(),
                next: Next::Continue,
                done: None,
            });
        }
        self.start_engine();
        self.refresh_audio();
        if let Some(engine) = &self.voice.engine {
            engine.record();
        }
    }

    fn unfinished_recording(&mut self) -> Option<&mut VoiceNote> {
        self.everyone_mut()
            .filter_map(|client| client.voice_note.as_mut())
            .find(|note| note.done.is_none())
    }

    fn end_recording(&mut self, keep: bool) {
        if let Some(engine) = &self.voice.engine {
            engine.stop_recording(keep);
        }
    }

    pub(super) fn finish_recording(&mut self) {
        let Some(note) = self.unfinished_recording() else {
            return;
        };
        if note.is_running() {
            note.next = Next::Keep;
            self.end_recording(true);
        }
        let until = Instant::now() + FINISH_WITHIN;
        while self.voice.engine.is_some() && self.unfinished_recording().is_some() {
            let left = until.saturating_duration_since(Instant::now());
            match self.inbox.recv_timeout(left) {
                Ok(message) => self.receive(message),
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    pub fn discard_recording(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        client.composer.focused = true;
        if client
            .voice_note
            .take()
            .is_some_and(|note| note.done.is_none())
        {
            self.end_recording(false);
            self.refresh_audio();
            self.stop_engine_if_unused();
        }
    }

    pub fn send_recording(&mut self) {
        if !self.can_submit() {
            return;
        }
        let Some(note) = self
            .client_mut()
            .and_then(|client| client.voice_note.as_mut())
        else {
            return;
        };
        let running = note.is_running();
        note.next = Next::Send;
        if running {
            self.end_recording(true);
        }
        self.deliver_recording();
    }

    pub(super) fn recording_grew(&mut self, seconds: f64, level: u8) {
        let Some(note) = self.unfinished_recording() else {
            return;
        };
        note.seconds = seconds;
        note.levels.push(level);
        let extra = note.levels.len().saturating_sub(SHOWN_LEVELS);
        note.levels.drain(..extra);
        if seconds >= LONGEST && note.is_running() {
            note.next = Next::Keep;
            self.end_recording(true);
        }
    }

    pub(super) fn recorded(&mut self, recording: Recording) {
        if let Some(note) = self.unfinished_recording() {
            note.seconds = recording.seconds;
            note.done = Some(Recorded {
                file: OutgoingFile {
                    name: VOICE_FILE.to_owned(),
                    size: u64::try_from(recording.ogg.len()).ok(),
                    source: FileSource::memory(recording.ogg),
                },
                clip: VoiceClip {
                    seconds: recording.seconds,
                    waveform: recording.waveform,
                },
            });
        }
        self.refresh_audio();
        self.stop_engine_if_unused();
        self.deliver_recording();
    }

    fn deliver_recording(&mut self) {
        for client in self.everyone_mut() {
            let ready = client
                .voice_note
                .take_if(|note| note.next == Next::Send && note.done.is_some());
            let Some((channel, recorded)) = ready.and_then(|note| Some((note.channel, note.done?)))
            else {
                continue;
            };
            let reply_to = if client.channel == Some(channel) {
                client.take_reply()
            } else {
                None
            };
            client.uploading += 1;
            client.jump = Some(Jump::Newest);
            client.composer.focused = true;
            client.session.send(Outgoing {
                files: vec![recorded.file],
                voice: Some(recorded.clip),
                reply_to,
                ..Outgoing::new(channel, String::new())
            });
        }
    }

    pub(super) fn recording_failed(&mut self) {
        let running = self
            .client()
            .and_then(|client| client.voice_note.as_ref())
            .is_some_and(VoiceNote::is_running);
        if running {
            let problem = self.voice.problem.clone();
            self.discard_recording();
            self.notify_problem(problem.unwrap_or_default());
        }
    }

    pub(super) fn follow_recording(&mut self) {
        let here = self
            .client()
            .and_then(|client| client.channel.filter(|channel| client.reads(*channel)));
        if let Some(note) = self.unfinished_recording()
            && Some(note.channel) != here
            && note.is_running()
        {
            note.next = Next::Keep;
            self.end_recording(true);
        }
    }
}
