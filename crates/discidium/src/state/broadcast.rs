mod send;
mod source;

use std::time::Duration;

use discidium_core::model::{ChannelId, UserId};
use discidium_core::voice::Status;
use discidium_core::{Session, SessionId};
use rune::{NativeSurface, Tx};

use super::State;
use crate::stream_audio::StreamAudio;
use source::Capture;
pub use source::Picker;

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
    pub audio: bool,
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

    pub(super) fn local(&self, user: UserId) -> Option<NativeSurface> {
        let live = self.camera.as_ref()?;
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
        if self.client().is_none_or(|c| c.session.id() != place.0) {
            self.broadcast_problem("Switch to the account in the call before sharing.".to_owned());
            return;
        }
        if !self
            .client()
            .is_some_and(|client| client.session.can_publish_video())
        {
            self.broadcast_problem("You can't share video in this call.".to_owned());
            return;
        }
        self.broadcast.place = Some(place);
        self.broadcast.chooser = Some(Chooser {
            kind,
            picker: if kind == Kind::Camera && self.broadcast.active(Kind::Screen) {
                Picker::Warning
            } else {
                Picker::open(kind, self.backend.wake.clone())
            },
            audio: false,
        });
    }

    pub fn confirm_camera_preview(&mut self) {
        if let Some(chooser) = &mut self.broadcast.chooser
            && matches!(chooser.picker, Picker::Warning)
        {
            chooser.picker = Picker::open(Kind::Camera, self.backend.wake.clone());
        }
    }

    pub fn select_source(&mut self, index: usize) {
        if let Some(chooser) = &mut self.broadcast.chooser {
            chooser.picker.pick(chooser.kind, index);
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
        let Some(Chooser {
            kind,
            picker:
                Picker::Preview {
                    capture,
                    ready: true,
                    ..
                },
            audio,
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
        if audio && self.voice.testing {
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
        if kind == Kind::Screen && audio {
            match StreamAudio::start(live.session.clone()) {
                Ok(stream) => live.audio = Some(stream),
                Err(problem) => return self.broadcast_problem(problem),
            }
        }
        match send::Sender::start(
            live.session.clone(),
            kind,
            live.capture.surface().clone(),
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
