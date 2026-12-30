mod limits;
mod outputs;
mod send;
mod source;

use std::time::Duration;

use discidium_core::model::{ChannelId, UserId};
use discidium_core::voice::Status;
use discidium_core::{Session, SessionId};
use discidium_video::Quality;
use rune::{NativeSurface, Tx};

use super::State;
use crate::stream_audio::StreamAudio;
use limits::Limits;
pub use outputs::{AudioMode, Outputs};
use source::Capture;
pub use source::{Choice, Picker};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Camera,
    Screen,
}

impl Kind {
    fn set(self, session: &Session, enabled: bool) -> bool {
        match self {
            Self::Camera => session.set_camera(enabled),
            Self::Screen => session.set_broadcast(enabled),
        }
    }
}

#[derive(Default)]
pub struct Broadcast {
    pub chooser: Option<Chooser>,
    camera: Option<Live>,
    screen: Option<Live>,
    place: Option<(SessionId, ChannelId)>,
}

pub struct Chooser {
    pub kind: Kind,
    pub picker: Picker,
    pub outputs: Outputs,
    pub window_audio: Option<outputs::WindowInfo>,
    pub app_icon: Option<rune::Pixels>,
    pub quality: Quality,
    pub limits: Limits,
}

struct Live {
    session: Session,
    kind: Kind,
    capture: Capture,
    sender: Option<send::Sender>,
    audio: Option<StreamAudio>,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.audio = None;
        self.sender = None;
        self.kind.set(&self.session, false);
    }
}

impl Live {
    fn problem(&self) -> Option<String> {
        if self.kind == Kind::Camera && !self.session.camera_enabled() {
            return Some("The camera stopped.".into());
        }
        if self.kind == Kind::Screen
            && self
                .session
                .broadcast()
                .is_none_or(|stream| stream.stage.is_over())
        {
            return Some("The screen share ended.".into());
        }
        self.capture
            .problem()
            .or_else(|| self.sender.as_ref().and_then(send::Sender::problem))
            .or_else(|| self.audio.as_ref().and_then(StreamAudio::problem))
    }
}

impl Broadcast {
    fn slot(&mut self, kind: Kind) -> &mut Option<Live> {
        match kind {
            Kind::Camera => &mut self.camera,
            Kind::Screen => &mut self.screen,
        }
    }

    pub fn sharing_audio(&self) -> bool {
        self.screen
            .as_ref()
            .is_some_and(|live| live.audio.is_some())
    }

    pub fn active(&self, kind: Kind) -> bool {
        match kind {
            Kind::Camera => self.camera.is_some(),
            Kind::Screen => self.screen.is_some(),
        }
    }

    pub(super) fn local(&self, user: UserId, kind: Kind) -> Option<NativeSurface> {
        let live = match kind {
            Kind::Camera => self.camera.as_ref()?,
            Kind::Screen => self.screen.as_ref()?,
        };
        (live.session.cache().me()?.id == user).then(|| live.capture.surface().clone())
    }

    fn empty(&self) -> bool {
        self.chooser.is_none() && self.camera.is_none() && self.screen.is_none()
    }
}

impl State {
    fn publishing_place(&self) -> Option<(SessionId, ChannelId)> {
        let (client, call) = self.call()?;
        (call.status == Status::Connected
            && client.online()
            && client.session.capabilities().video
            && !client.is_locked())
        .then_some((client.session.id(), call.channel))
    }

    pub(super) fn disconnect_capture(&mut self) {
        let sharing = self.broadcast.camera.is_some() || self.broadcast.screen.is_some();
        self.broadcast = Broadcast::default();
        if sharing {
            self.broadcast_problem("Sharing stopped when the connection dropped.".into());
        }
    }

    pub fn toggle_capture(&mut self, kind: Kind) {
        if self.broadcast.slot(kind).take().is_some() {
            return;
        }
        let Some(place) = self.publishing_place() else {
            return;
        };
        let Some(client) = self.client().filter(|c| c.session.id() == place.0) else {
            self.broadcast_problem("Switch to the account in the call before sharing.".to_owned());
            return;
        };
        if !client.session.can_publish_video() {
            self.broadcast_problem("You can't share video in this call.".to_owned());
            return;
        }
        let limits = Limits::for_call(&client.session, place.1);
        self.broadcast.place = Some(place);
        self.broadcast.chooser = Some(Chooser {
            kind,
            limits,
            picker: if kind == Kind::Camera && self.broadcast.active(Kind::Screen) {
                Picker::Warning
            } else {
                Picker::open(kind, limits, self.backend.wake.clone())
            },
            outputs: Outputs::default(),
            window_audio: None,
            app_icon: None,
            quality: self
                .broadcast
                .chooser
                .as_ref()
                .filter(|chooser| chooser.kind == kind && limits.allows(chooser.quality))
                .map_or_else(Quality::default, |chooser| chooser.quality),
        });
    }

    pub fn confirm_camera_preview(&mut self) {
        if let Some(chooser) = &mut self.broadcast.chooser
            && matches!(chooser.picker, Picker::Warning)
        {
            chooser.picker = Picker::open(Kind::Camera, chooser.limits, self.backend.wake.clone());
        }
    }

    pub fn preview_thumbnail(&mut self, index: usize) {
        if let Some(Chooser {
            kind: Kind::Screen,
            picker: Picker::List(list),
            ..
        }) = &mut self.broadcast.chooser
            && let Some(choice) = list.get_mut(index)
        {
            choice.load_thumbnail(self.backend.wake.clone());
        }
    }

    pub fn select_source(&mut self, index: usize) {
        if let Some(chooser) = &mut self.broadcast.chooser {
            if self.backend.audio
                && !self.voice.testing
                && let Picker::List(list) = &chooser.picker
                && let Some((number, name)) =
                    list.get(index).and_then(|choice| choice.window.clone())
            {
                chooser.window_audio = Some(outputs::window_audio(&self.backend, number, name));
            }
            chooser.picker.pick(chooser.kind, chooser.limits, index);
        }
    }

    pub fn cancel_capture_preview(&mut self) {
        self.broadcast.chooser = None;
    }

    fn broadcast_problem(&mut self, problem: String) {
        if let Some(client) = self.client_mut() {
            client.notice = Some(problem);
        }
    }

    pub fn start_sharing(&mut self) {
        if !self
            .broadcast
            .chooser
            .as_ref()
            .is_some_and(Chooser::audio_ready)
        {
            return;
        }
        let Some(Chooser {
            kind,
            picker:
                Picker::Preview {
                    capture,
                    size: Some(_),
                    ..
                },
            outputs,
            quality,
            ..
        }) = self.broadcast.chooser.take()
        else {
            return;
        };
        let Some((id, channel)) = self.publishing_place() else {
            return;
        };
        if self.broadcast.place != Some((id, channel)) || capture.problem().is_some() {
            return;
        }
        let Some(client) = self.client().filter(|c| c.session.id() == id) else {
            return;
        };
        let session = client.session.clone();
        if kind == Kind::Screen && !Limits::for_call(&session, channel).allows(quality) {
            self.broadcast_problem(
                "That quality is no longer available in this call. Choose a lower setting.".into(),
            );
            return;
        }
        let media = if outputs.media {
            let Some(engine) = self.voice.engine.clone() else {
                return self.broadcast_problem("Discidium audio is unavailable.".into());
            };
            Some(engine)
        } else {
            None
        };
        let audio = outputs.playback();
        if audio.is_some() && self.voice.testing {
            self.broadcast_problem("Stop the microphone test before sharing system audio.".into());
            return;
        }
        if !kind.set(&session, true) {
            self.broadcast_problem("You can't share video in this call.".into());
            return;
        }
        let mut live = Live {
            session,
            kind,
            capture,
            sender: None,
            audio: None,
        };
        if kind == Kind::Screen
            && let Some(playback) = audio
        {
            match StreamAudio::start(live.session.clone(), playback, media) {
                Ok(stream) => live.audio = Some(stream),
                Err(problem) => return self.broadcast_problem(problem),
            }
        }
        match send::Sender::start(
            live.session.clone(),
            kind,
            live.capture.surface().clone(),
            quality,
            self.backend.wake.clone(),
        ) {
            Ok(sender) => live.sender = Some(sender),
            Err(problem) => return self.broadcast_problem(problem),
        }
        *self.broadcast.slot(kind) = Some(live);
    }

    pub(super) fn poll_broadcast(&mut self, tx: &mut Tx) -> bool {
        if self.broadcast.empty() {
            return false;
        }
        if self.broadcast.place != self.publishing_place() {
            self.broadcast = Broadcast::default();
            return true;
        }
        let mut changed = false;
        if self.broadcast.chooser.is_some()
            && self.client().is_none_or(|client| {
                Some(client.session.id()) != self.broadcast.place.map(|p| p.0)
                    || !client.session.can_publish_video()
            })
        {
            self.cancel_capture_preview();
            changed = true;
        }
        if let Some(chooser) = &mut self.broadcast.chooser {
            changed |= chooser.picker.poll();
            if !matches!(chooser.picker, Picker::Preview { .. }) {
                chooser.window_audio = None;
            } else {
                changed |= chooser.poll_audio(&self.backend);
            }
            if matches!(chooser.picker, Picker::Preview { .. }) {
                tx.wake_after(Duration::from_millis(100));
            }
        }
        for kind in [Kind::Camera, Kind::Screen] {
            let slot = self.broadcast.slot(kind);
            if let Some(live) = slot {
                tx.wake_after(Duration::from_millis(250));
                if let Some(problem) = live.problem() {
                    *slot = None;
                    self.broadcast_problem(problem);
                    changed = true;
                }
            }
        }
        changed
    }
}
