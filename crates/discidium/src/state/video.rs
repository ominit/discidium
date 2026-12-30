use std::collections::{BTreeMap, BTreeSet};

use discidium_audio::Engine;
use discidium_core::model::UserId;
use discidium_core::voice::{Frame, Heard};
use discidium_core::{CallAudio, Feed, StreamState};
use rune::NativeSurface;
use tokio::sync::mpsc::UnboundedSender;

use super::broadcast::Kind;
use super::stage::{Scene, Tile};
use super::*;
use crate::screens::Wall;
use crate::snapshot::{ChannelItem, VoiceUser};

pub const CHANNELS: &str = "channels";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    pub channel: ChannelId,
    pub open: bool,
}

impl From<&ChannelItem> for Room {
    fn from(item: &ChannelItem) -> Self {
        Self {
            channel: item.id,
            open: item.joinable,
        }
    }
}

#[derive(Default)]
pub struct Viewer {
    wall: Arc<Wall>,
    pub(super) focused: Option<Feed>,
    full_screen: bool,
    window_full: bool,
    channels_at: f32,
    scrolled_away: BTreeSet<Feed>,
    measured: BTreeMap<Feed, (f32, f32)>,
    news: u64,
}

struct StreamSpeakers(Option<Engine>);

impl CallAudio for StreamSpeakers {
    fn send_to(&self, _frames: UnboundedSender<Frame>) {}

    fn hear(&self, heard: Heard) {
        if let Some(engine) = &self.0 {
            engine.hear_stream(heard);
        }
    }

    fn leave(&self, user: UserId) {
        if let Some(engine) = &self.0 {
            engine.leave_stream(user);
        }
    }
}

fn pixels((width, height): (f32, f32), scale: f32) -> f64 {
    f64::from(width * scale) * f64::from(height * scale)
}

impl State {
    pub(super) fn is_me(client: &ClientScreen, user: UserId) -> bool {
        client.snapshot.me.as_ref().is_some_and(|me| me.id == user)
    }

    pub fn can_watch(&self, room: Room, user: &VoiceUser) -> bool {
        let Some(client) = self.client() else {
            return false;
        };
        user.streaming
            && client.session.capabilities().video
            && !Self::is_me(client, user.id)
            && (room.open
                || self
                    .call_here()
                    .is_some_and(|call| call.channel == room.channel))
    }

    pub fn stream_of(&self, user: UserId) -> Option<ChannelId> {
        let snapshot = &self.client()?.snapshot;
        let streams = |room: Room, people: &[VoiceUser]| {
            let mut people = people.iter();
            people
                .any(|person| person.id == user && self.can_watch(room, person))
                .then_some(room.channel)
        };
        let private = snapshot.channel.as_ref().and_then(|channel| {
            let room = Room {
                channel: channel.id,
                open: true,
            };
            streams(room, &channel.call.as_ref()?.people)
        });
        let mut servers = snapshot.channels.iter();
        private
            .or_else(|| servers.find_map(|channel| streams(channel.into(), &channel.voice)))
            .filter(|_| !self.is_watching(user))
    }

    pub fn watched(&self) -> Option<StreamState> {
        self.call()?.0.session.stream()
    }

    pub fn is_watching(&self, user: UserId) -> bool {
        self.watched()
            .is_some_and(|stream| stream.owner == user && !stream.stage.is_over())
    }

    pub const fn is_full_screen(&self) -> bool {
        self.viewer.full_screen
    }

    pub fn picture(&self, feed: Feed) -> Option<NativeSurface> {
        let (user, kind) = match feed {
            Feed::Camera(user) => (user, Kind::Camera),
            Feed::Stream(user) => (user, Kind::Screen),
        };
        if Self::is_me(self.client()?, user) {
            self.broadcast.local(user, kind)
        } else {
            self.viewer.wall.picture(feed)
        }
    }

    fn feeds_on_screen(&self, scene: &Scene, scale: f32) -> BTreeMap<Feed, f64> {
        let Some(client) = self.client() else {
            return BTreeMap::new();
        };
        if client.settings.is_some() || client.is_locked() || self.chat_covers_stage() {
            return BTreeMap::new();
        }
        let wanted = |tile: &Tile| {
            if Self::is_me(client, tile.user) {
                return None;
            }
            let size = self.viewer.measured.get(&tile.feed).unwrap_or(&tile.size);
            tile.showing
                .is_video()
                .then(|| (tile.feed, pixels(*size, scale)))
        };
        scene
            .focused
            .iter()
            .chain(
                scene
                    .tiles
                    .iter()
                    .filter(|tile| !self.viewer.scrolled_away.contains(&tile.feed)),
            )
            .filter_map(wanted)
            .collect()
    }

    fn focused_on_own_stream(&self) -> bool {
        matches!(self.viewer.focused, Some(Feed::Stream(user))
            if self.call().is_some_and(|(client, _)| Self::is_me(client, user)))
    }

    pub(super) fn update_video(
        &mut self,
        scene: Option<&Scene>,
        on_stage: bool,
        tx: &mut Tx,
    ) -> bool {
        let feeds = scene
            .map(|scene| self.feeds_on_screen(scene, tx.scale()))
            .unwrap_or_default();
        let session = self
            .call_here()
            .and(self.client())
            .map(|client| &client.session);
        let wanted: BTreeSet<Feed> = feeds.keys().copied().collect();
        self.viewer
            .wall
            .arrange(&wanted, session, &self.backend.wake);
        if let Some(session) = session {
            session.show_feeds(&feeds);
        } else if let Some((client, _)) = self.call() {
            client.session.show_feeds(&BTreeMap::new());
        }
        let stopped = !self.broadcast.active(Kind::Screen) && self.focused_on_own_stream();
        if stopped {
            self.reset_gallery();
        }
        if self.viewer.full_screen && !on_stage {
            self.viewer.full_screen = false;
        }
        if self.viewer.window_full != self.viewer.full_screen {
            self.viewer.window_full = self.viewer.full_screen;
            tx.set_full_screen(self.viewer.full_screen);
            if !self.viewer.full_screen {
                tx.scroll_to_instant(CHANNELS, 0.0, self.viewer.channels_at);
            }
        }
        let news = self.viewer.wall.news();
        std::mem::replace(&mut self.viewer.news, news) != news || stopped
    }

    pub fn measure_tile(&mut self, feed: Feed, width: f32, height: f32) {
        self.viewer.measured.insert(feed, (width, height));
    }

    pub fn scroll_tile(&mut self, feed: Feed, visible: bool) {
        if visible {
            self.viewer.scrolled_away.remove(&feed);
        } else {
            self.viewer.scrolled_away.insert(feed);
        }
    }

    pub fn focus_tile(&mut self, feed: Feed) {
        self.viewer.scrolled_away.clear();
        self.viewer.measured.clear();
        self.viewer.focused = (self.viewer.focused != Some(feed)).then_some(feed);
    }

    pub const fn keep_channels_place(&mut self, at: f32) {
        if !self.viewer.full_screen {
            self.viewer.channels_at = at;
        }
    }

    pub fn toggle_full_screen(&mut self) {
        self.push_to_talk(false);
        self.viewer.measured.clear();
        self.viewer.scrolled_away.clear();
        self.viewer.full_screen = !self.viewer.full_screen;
    }

    pub fn fill_screen_with(&mut self, feed: Feed) {
        if self.viewer.full_screen {
            self.leave_full_screen();
        } else {
            self.viewer.focused = Some(feed);
            self.toggle_full_screen();
        }
    }

    pub(super) fn leave_full_screen(&mut self) -> bool {
        if self.viewer.full_screen {
            self.toggle_full_screen();
            return true;
        }
        false
    }

    pub fn watch_stream(&mut self, channel: ChannelId, user: UserId) {
        if self.client().is_none_or(|client| Self::is_me(client, user)) {
            return;
        }
        self.close_profile();
        self.join_voice(channel);
        if self.is_watching(user) {
            return;
        }
        let speakers = Arc::new(StreamSpeakers(self.voice.engine.clone()));
        let Some(client) = self.client().filter(|_| self.call_here().is_some()) else {
            return;
        };
        client.session.watch_stream(user, speakers);
        self.viewer.measured.clear();
        self.viewer.focused = Some(Feed::Stream(user));
    }

    pub fn stop_watching(&mut self) {
        if let Some((client, _)) = self.call() {
            client.session.stop_watching();
        }
        if self.focused_on_own_stream() {
            return;
        }
        if matches!(self.viewer.focused, Some(Feed::Stream(_))) {
            self.viewer.focused = None;
        }
        self.viewer.full_screen = false;
    }

    pub(super) fn close_video(&mut self) {
        self.broadcast = Default::default();
        self.reset_gallery();
    }

    fn reset_gallery(&mut self) {
        self.viewer.focused = None;
        self.viewer.full_screen = false;
        self.viewer.measured.clear();
        self.viewer.scrolled_away.clear();
    }

    pub fn stream_volume(&self, user: UserId) -> u16 {
        let volumes = &self.settings.voice.stream_volumes;
        volumes.get(&user).copied().unwrap_or(100)
    }

    pub fn set_stream_volume(&mut self, user: UserId, percent: u16) {
        self.change_settings(|settings| {
            if percent == 100 {
                settings.voice.stream_volumes.remove(&user);
            } else {
                settings.voice.stream_volumes.insert(user, percent);
            }
        });
    }

    pub(super) fn show_video(&self, session: &discidium_core::Session) {
        session.show_video_on(Arc::clone(&self.viewer.wall) as _);
    }
}
