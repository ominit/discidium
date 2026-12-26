use discidium_audio::Recording;
use discidium_core::VoiceMessage;

use super::*;

const LONGEST: f64 = 20.0 * 60.0;
pub const SHOWN_LEVELS: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    Continue,
    Keep,
    Send,
}

pub struct VoiceNote {
    pub channel: ChannelId,
    pub seconds: f64,
    pub levels: Vec<u8>,
    next: Next,
    done: Option<Recording>,
}

impl VoiceNote {
    pub fn is_running(&self) -> bool {
        self.next == Next::Continue && self.done.is_none()
    }

    pub fn is_sending(&self) -> bool {
        self.next == Next::Send
    }
}

impl State {
    pub fn start_recording(&mut self) {
        let Some(channel) = self.client().and_then(|client| client.channel) else {
            return;
        };
        if self.voice_note.is_some() {
            self.notify_problem(
                "You already have a voice message waiting in another channel.".to_owned(),
            );
            return;
        }
        self.stop_listening();
        self.voice_note = Some(VoiceNote {
            channel,
            seconds: 0.0,
            levels: Vec::new(),
            next: Next::Continue,
            done: None,
        });
        self.start_engine();
        self.refresh_audio();
        if let Some(engine) = &self.voice.engine {
            engine.record();
        }
    }

    fn end_recording(&mut self, keep: bool) {
        if let Some(engine) = &self.voice.engine {
            engine.stop_recording(keep);
        }
    }

    pub fn discard_recording(&mut self) {
        if self
            .voice_note
            .take()
            .is_some_and(|note| note.done.is_none())
        {
            self.end_recording(false);
            self.refresh_audio();
            self.stop_engine_if_unused();
        }
        if let Some(client) = self.client_mut() {
            client.composer.focused = true;
        }
    }

    pub fn send_recording(&mut self) {
        let Some(note) = &mut self.voice_note else {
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
        let Some(note) = &mut self.voice_note else {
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
        if let Some(note) = &mut self.voice_note {
            note.seconds = recording.seconds;
            note.done = Some(recording);
        }
        self.refresh_audio();
        self.stop_engine_if_unused();
        self.deliver_recording();
    }

    fn deliver_recording(&mut self) {
        let Some(note) = self
            .voice_note
            .take_if(|note| note.next == Next::Send && note.done.is_some())
        else {
            return;
        };
        let (Some(client), Some(recording)) = (self.client_mut(), note.done) else {
            return;
        };
        let reply_to = if client.channel == Some(note.channel) {
            client.take_reply()
        } else {
            None
        };
        client.uploading += 1;
        client.jump = Some(Jump::Newest);
        client.composer.focused = true;
        client.session.send_voice_message(
            note.channel,
            VoiceMessage {
                ogg: recording.ogg,
                seconds: recording.seconds,
                waveform: recording.waveform,
            },
            reply_to,
        );
    }

    pub(super) fn recording_failed(&mut self) {
        if self.voice_note.as_ref().is_some_and(VoiceNote::is_running) {
            let problem = self.voice.problem.clone();
            self.discard_recording();
            self.notify_problem(problem.unwrap_or_default());
        }
    }

    pub(super) fn follow_recording(&mut self) {
        let here = self
            .client()
            .and_then(|client| client.channel.filter(|channel| client.reads(*channel)));
        if let Some(note) = &mut self.voice_note
            && Some(note.channel) != here
            && note.is_running()
        {
            note.next = Next::Keep;
            self.end_recording(true);
        }
    }
}
