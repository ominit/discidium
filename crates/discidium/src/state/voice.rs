use std::collections::BTreeSet;

use discidium_audio::{AudioEvent, Chime, Devices, Engine, Ring};
use discidium_core::model::UserId;
use discidium_core::voice::{Frame, Heard, Status};
use discidium_core::{CallAudio, CallEnd, CallState};
use tokio::sync::mpsc::UnboundedSender;

use super::*;
use crate::settings::VoiceSettings;

const USUAL_BITRATE: i32 = 64_000;
const LAST_SOUND: Duration = Duration::from_millis(400);

#[derive(Default)]
pub struct Desk {
    pub(super) engine: Option<Engine>,
    session: Option<SessionId>,
    status: Option<Status>,
    bitrate: Option<i32>,
    closing: Option<Instant>,
    present: BTreeSet<UserId>,
    pub talking: BTreeSet<UserId>,
    pub devices: Devices,
    pub level: Option<f32>,
    pub would_send: bool,
    input_error: Option<String>,
    output_error: Option<String>,
    pub problem: Option<String>,
    pub testing: bool,
    pub calls: calls::Ringing,
}

struct Speakers(Option<Engine>);

impl CallAudio for Speakers {
    fn send_to(&self, frames: UnboundedSender<Frame>) {
        if let Some(engine) = &self.0 {
            engine.send_to(frames);
        }
    }

    fn hear(&self, heard: Heard) {
        if let Some(engine) = &self.0 {
            engine.hear(heard);
        }
    }

    fn leave(&self, user: UserId) {
        if let Some(engine) = &self.0 {
            engine.leave(user);
        }
    }
}

impl State {
    pub fn call(&self) -> Option<(&ClientScreen, CallState)> {
        let id = self.voice.session?;
        let client = self.everyone().find(|client| client.session.id() == id)?;
        Some((client, client.session.call()?))
    }

    pub fn call_here(&self) -> Option<CallState> {
        self.client()
            .filter(|client| self.voice.session == Some(client.session.id()))
            .and_then(|client| client.session.call())
    }

    pub(super) fn start_engine(&mut self) {
        self.voice.closing = None;
        if self.voice.engine.is_some() || !self.backend.audio {
            return;
        }
        let settings = self.audio_settings();
        let (inbox, wake) = (self.inbox_tx.clone(), Arc::clone(&self.backend.wake));
        let engine = Engine::start(settings, move |event| {
            let _ = inbox.send(Inbox::Audio(event));
            wake();
        });
        match engine {
            Ok(engine) => self.voice.engine = Some(engine),
            Err(error) => warn!(%error, "audio could not start"),
        }
    }

    pub(super) fn audio_settings(&self) -> discidium_audio::Settings {
        let mut settings = self.settings.voice.audio(
            self.voice.bitrate.unwrap_or(USUAL_BITRATE),
            self.voice.testing,
            self.wants_microphone(),
        );
        if let Some(open) = &mut settings.push_to_talk {
            *open = self.talk.held();
        }
        settings
    }

    pub(super) fn ring(&mut self, ring: Option<Ring>) {
        if self.voice.calls.sound == ring {
            return;
        }
        self.voice.calls.sound = ring;
        if ring.is_some() {
            self.start_engine();
        }
        if let Some(engine) = &self.voice.engine {
            engine.ring(ring);
        }
        self.stop_engine_if_unused();
    }

    pub(super) fn refresh_audio(&self) {
        if let Some(engine) = &self.voice.engine {
            engine.set(self.audio_settings());
        }
    }

    fn wants_microphone(&self) -> bool {
        self.voice.session.is_some()
            || self.voice.testing
            || self
                .everyone()
                .filter_map(|client| client.voice_note.as_ref())
                .any(super::recording::VoiceNote::is_running)
    }

    pub(super) fn stop_engine_if_unused(&mut self) {
        self.refresh_audio();
        let playing = self.listening.now.as_ref().is_some_and(|now| now.playing);
        let ringing = self.voice.calls.sound.is_some();
        if !playing && !ringing && !self.wants_microphone() {
            self.voice.closing = Some(Instant::now() + LAST_SOUND);
        } else {
            self.refresh_audio();
        }
    }

    pub(super) fn close_audio_when_due(&mut self, tx: &mut Tx) {
        let settings_open = self
            .client()
            .is_some_and(|client| client.settings == Some(SettingsPage::Voice));
        if !settings_open {
            self.stop_test();
        }
        let Some(due) = self.voice.closing else {
            return;
        };
        let now = Instant::now();
        if now < due {
            tx.wake_after(due.saturating_duration_since(now));
            return;
        }
        self.voice.closing = None;
        self.voice.engine = None;
        self.voice.input_error = None;
        self.voice.output_error = None;
        self.voice.problem = None;
    }

    fn sound(&self, chime: Chime) {
        if let Some(engine) = &self.voice.engine
            && self.settings.voice.sounds
        {
            engine.chime(chime);
        }
    }

    pub fn join_voice(&mut self, channel: ChannelId) {
        self.select_channel(channel);
        self.enter_voice(channel);
    }

    pub(super) fn enter_voice(&mut self, channel: ChannelId) {
        self.voice.calls.asking = None;
        if self.call_here().is_some_and(|call| call.channel == channel) {
            return;
        }
        if let Some((client, _)) = self.call()
            && self
                .client()
                .is_none_or(|here| here.session.id() != client.session.id())
        {
            client.session.leave_call();
        }
        let Some((session, guild, bitrate)) = self.client().and_then(|client| {
            let known = client.session.cache().channel(channel)?.clone();
            let bitrate = known
                .bitrate
                .and_then(|bitrate| i32::try_from(bitrate).ok());
            Some((client.session.clone(), known.guild_id, bitrate))
        }) else {
            return;
        };
        self.forget_test();
        self.voice.calls.alone = None;
        self.voice.bitrate = bitrate;
        self.talk.release();
        self.voice.session = Some(session.id());
        self.start_engine();
        self.voice.status = None;
        self.voice.talking.clear();
        self.voice.present.clear();
        self.close_video();
        let audio = Arc::new(Speakers(self.voice.engine.clone()));
        let (muted, deafened) = self.silence();
        session.join_call(guild, channel, muted, deafened, audio);
        self.refresh_audio();
    }

    fn silence(&self) -> (bool, bool) {
        let voice = &self.settings.voice;
        let deafened = voice.deafened || self.voice.testing;
        (voice.muted || deafened, deafened)
    }

    fn tell_silence(&self) {
        if let Some((client, _)) = self.call() {
            let (muted, deafened) = self.silence();
            client.session.silence_call(muted, deafened);
        }
    }

    pub fn leave_voice(&mut self) {
        if let Some((client, _)) = self.call() {
            client.session.leave_call();
        }
        self.sound(Chime::Left);
        self.end_call();
    }

    fn end_call(&mut self) {
        self.voice.calls.alone = None;
        self.forget_test();
        self.talk.release();
        self.voice.session = None;
        self.voice.status = None;
        self.voice.talking.clear();
        self.voice.present.clear();
        self.close_video();
        self.stop_engine_if_unused();
    }

    pub fn toggle_microphone(&mut self) {
        self.change_silence(|voice| {
            if voice.deafened {
                voice.deafened = false;
                voice.muted = false;
            } else {
                voice.muted = !voice.muted;
            }
        });
    }

    pub fn toggle_deafen(&mut self) {
        self.change_silence(|voice| voice.deafened = !voice.deafened);
    }

    fn change_silence(&mut self, change: impl FnOnce(&mut VoiceSettings)) {
        self.sync_windows();
        let before = self.settings.voice.clone();
        change(&mut self.settings.voice);
        self.voice_settings_changed(&before);
        self.backend.settings.save(&self.settings);
    }

    pub(super) fn voice_settings_changed(&mut self, before: &VoiceSettings) {
        let now = &self.settings.voice;
        if before.push_to_talk != now.push_to_talk
            || before.talk_key != now.talk_key
            || now.muted
            || now.deafened
        {
            self.talk.release();
        }
        self.refresh_audio();
        let now = &self.settings.voice;
        let chime = match (
            now.deafened != before.deafened,
            now.deafened,
            now.muted != before.muted,
            now.muted,
        ) {
            (true, true, ..) => Some(Chime::Deafened),
            (true, false, ..) => Some(Chime::Undeafened),
            (false, _, true, true) => Some(Chime::Muted),
            (false, _, true, false) => Some(Chime::Unmuted),
            (false, _, false, _) => None,
        };
        let Some(chime) = chime else {
            return;
        };
        self.sound(chime);
        self.tell_silence();
    }

    pub fn volume_of(&self, user: UserId) -> u16 {
        let volumes = &self.settings.voice.volumes;
        volumes.get(&user).copied().unwrap_or(100)
    }

    pub fn set_volume(&mut self, user: UserId, percent: u16) {
        self.change_settings(|settings| {
            if percent == 100 {
                settings.voice.volumes.remove(&user);
            } else {
                settings.voice.volumes.insert(user, percent);
            }
        });
    }

    pub(super) fn list_devices(&self) {
        if !self.backend.audio {
            return;
        }
        let (inbox, wake) = (self.inbox_tx.clone(), Arc::clone(&self.backend.wake));
        self.backend.runtime.spawn_blocking(move || {
            let _ = inbox.send(Inbox::AudioDevices(Devices::list()));
            wake();
        });
    }

    pub fn test_microphone(&mut self) {
        if self.voice.testing {
            self.stop_test();
            return;
        }
        if self.broadcast.sharing_audio() {
            return;
        }
        self.talk.release();
        self.voice.testing = true;
        self.start_engine();
        self.refresh_audio();
        self.tell_silence();
    }

    fn stop_test(&mut self) {
        if self.forget_test() {
            self.stop_engine_if_unused();
            self.tell_silence();
        }
    }

    fn forget_test(&mut self) -> bool {
        self.voice.level = None;
        self.voice.would_send = false;
        std::mem::take(&mut self.voice.testing)
    }

    pub(super) fn audio_event(&mut self, event: AudioEvent) {
        match event {
            AudioEvent::Talking { user, on } => {
                let me = self
                    .call()
                    .and_then(|(client, _)| client.session.cache().me().map(|me| me.id));
                let Some(user) = user.or(me) else {
                    return;
                };
                if on {
                    self.voice.talking.insert(user);
                } else {
                    self.voice.talking.remove(&user);
                }
            }
            AudioEvent::Level {
                decibels,
                would_send,
            } => {
                if self.voice.testing {
                    self.voice.level = Some(decibels);
                    self.voice.would_send = would_send;
                }
            }
            AudioEvent::InputFailed(error) => {
                self.voice.input_error = Some(format!("Your microphone isn't working: {error}"));
                self.voice.problem.clone_from(&self.voice.input_error);
                self.recording_failed();
            }
            AudioEvent::InputRecovered => {
                self.voice.input_error = None;
                self.voice.problem.clone_from(&self.voice.output_error);
            }
            AudioEvent::OutputFailed(error) => {
                self.voice.output_error = Some(format!("Your speakers aren't working: {error}"));
                self.voice.problem.clone_from(&self.voice.output_error);
            }
            AudioEvent::OutputRecovered => {
                self.voice.output_error = None;
                self.voice.problem.clone_from(&self.voice.input_error);
            }
            AudioEvent::Playing(progress) => self.sound_progress(progress),
            AudioEvent::Recording { seconds, level } => self.recording_grew(seconds, level),
            AudioEvent::Recorded(recording) => self.recorded(recording),
        }
    }

    pub(super) fn call_event(&mut self, session: SessionId, event: &ClientEvent) {
        if let ClientEvent::CallAnswer { channel, answer } = event {
            self.answer_to_calling(session, *channel, answer);
            return;
        }
        if self.voice.session != Some(session) {
            return;
        }
        if let ClientEvent::Connection(connection) = event
            && *connection != ConnectionState::Connected
        {
            self.disconnect_capture();
            return;
        }
        if let ClientEvent::CallEnded(why) = event {
            let notice = match why {
                CallEnd::Disconnected => "You were disconnected from the call.",
                CallEnd::JoinedElsewhere => "You joined a call from another device.",
                CallEnd::Failed => "The call was lost. Join again to reconnect.",
            };
            self.sound(Chime::Left);
            self.end_call();
            if let Some(client) = self.client_mut() {
                client.notice = Some(notice.to_owned());
            }
            return;
        }
        let present = matches!(event, ClientEvent::CallChanged)
            || matches!(event, ClientEvent::Gateway(event)
                if matches!(event.as_ref(), Event::VoiceStateUpdate(_)));
        if !present {
            return;
        }
        let Some((status, now)) = self.call().map(|(client, call)| {
            let now = client.session.cache().in_voice(call.channel);
            (call.status, now)
        }) else {
            return;
        };
        let was_in = self.voice.status == Some(Status::Connected);
        let is_in = status == Status::Connected;
        if !is_in && self.talk.held() {
            self.talk.release();
            self.refresh_audio();
        }
        if is_in && self.voice.status.is_none() {
            self.sound(Chime::Joined);
        } else if was_in && is_in && !self.voice.testing {
            if now.difference(&self.voice.present).next().is_some() {
                self.sound(Chime::Joined);
            } else if self.voice.present.difference(&now).next().is_some() {
                self.sound(Chime::Left);
            }
        }
        if is_in {
            self.voice.status = Some(status);
        }
        self.voice.present = now;
    }
}
