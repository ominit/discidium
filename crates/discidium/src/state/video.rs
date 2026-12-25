use std::collections::{BTreeMap, BTreeSet};

use discidium_audio::Engine;
use discidium_core::model::UserId;
use discidium_core::voice::{Camera, Frame, Heard};
use discidium_core::{CallAudio, Feed, StreamStage, StreamState};
use rune::NativeSurface;
use tokio::sync::mpsc::UnboundedSender;

use super::*;
use crate::screens::Wall;
use crate::snapshot::{ChannelItem, VoiceUser};

pub const STAGE_SHARE: f32 = 0.75;
pub const GAP: f32 = 8.0;
const WIDE: f32 = 16.0 / 9.0;
const STRIP: (f32, f32) = (144.0, 81.0);
const SMALLEST: (f32, f32) = (160.0, 90.0);
const LOWEST: f32 = 140.0;
const CONTROLS: f32 = 44.0;
const AROUND: f32 = 104.0;
const CHIPS: f32 = 40.0;
const MANY_CHIPS: f32 = 80.0;
const FEW: usize = 4;
const USUAL_ROOM: (f32, f32) = (600.0, 600.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Showing {
    Loading,
    Playing,
    Paused,
    Over(StreamStage),
}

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

struct Gathering<'a> {
    client: &'a ClientScreen,
    channel: ChannelId,
    people: &'a [VoiceUser],
    missing: usize,
}

#[derive(Clone, Debug)]
pub struct Tile {
    pub feed: Feed,
    pub name: String,
    pub muted: bool,
    pub deafened: bool,
    pub showing: Showing,
    pub size: (f32, f32),
}

#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub focused: Option<Tile>,
    pub tiles: Vec<Tile>,
    pub chips: f32,
}

#[derive(Default)]
pub struct Viewer {
    wall: Arc<Wall>,
    focused: Option<Feed>,
    full_screen: bool,
    window_full: bool,
    scrolled_away: BTreeSet<Feed>,
    measured: BTreeMap<Feed, (f32, f32)>,
    room: Option<(f32, f32)>,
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

fn largest_tile(count: usize, (width, height): (f32, f32)) -> (f32, f32) {
    let count = u16::try_from(count).unwrap_or(u16::MAX);
    let best = (1..=count.min(8))
        .map(|columns| {
            let rows = count.div_ceil(columns);
            let share =
                |room: f32, parts: u16| (room - GAP * f32::from(parts - 1)) / f32::from(parts);
            share(width, columns).min(share(height, rows) * WIDE)
        })
        .fold(SMALLEST.0, f32::max)
        .floor();
    (best, (best / WIDE).floor())
}

impl State {
    fn call_room(&self) -> Option<Gathering<'_>> {
        let call = self.call_here()?;
        let client = self.client()?;
        if call.guild.is_some() {
            let mut channels = client.snapshot.channels.iter();
            let item = channels.find(|channel| channel.id == call.channel)?;
            return Some(Gathering {
                client,
                channel: item.id,
                people: &item.voice,
                missing: 0,
            });
        }
        let shown = client.snapshot.channel.as_ref()?;
        let private = shown.call.as_ref().filter(|_| shown.id == call.channel)?;
        Some(Gathering {
            client,
            channel: shown.id,
            people: &private.people,
            missing: private.ringing.len() + private.away.len(),
        })
    }

    fn is_me(client: &ClientScreen, user: UserId) -> bool {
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

    fn showing(&self, client: &ClientScreen, feed: Feed) -> Showing {
        let lit = self.viewer.wall.picture(feed).is_some();
        let playing = if lit {
            Showing::Playing
        } else {
            Showing::Loading
        };
        match feed {
            Feed::Camera(user) => match client.session.camera(user) {
                Some(Camera::Paused) => Showing::Paused,
                Some(Camera::On | Camera::Off) | None => playing,
            },
            Feed::Stream(_) => match client.session.stream().map(|stream| stream.stage) {
                Some(StreamStage::Live) => playing,
                Some(StreamStage::Paused) => Showing::Paused,
                Some(StreamStage::Asking | StreamStage::Connecting) | None => Showing::Loading,
                Some(stage) => Showing::Over(stage),
            },
        }
    }

    pub fn scene(&self) -> Option<Scene> {
        let Gathering {
            client,
            channel,
            people,
            missing,
        } = self.call_room()?;
        if client.channel != Some(channel) || !client.session.capabilities().video {
            return None;
        }
        let stream = client.session.stream().map(|stream| {
            let user = people.iter().find(|user| user.id == stream.owner);
            let name = user.map_or_else(|| "The stream".to_owned(), |user| user.name.clone());
            (Feed::Stream(stream.owner), name, None)
        });
        let cameras = people
            .iter()
            .filter(|user| user.camera && !Self::is_me(client, user.id))
            .map(|user| (Feed::Camera(user.id), user.name.clone(), Some(user)));
        let mut tiles: Vec<Tile> = stream
            .into_iter()
            .chain(cameras)
            .map(|(feed, name, user)| Tile {
                feed,
                name,
                muted: user.is_some_and(|user| user.muted),
                deafened: user.is_some_and(|user| user.deafened),
                showing: self.showing(client, feed),
                size: STRIP,
            })
            .collect();
        if tiles.is_empty() {
            return None;
        }
        let hidden = people.iter().filter(|user| {
            let camera = Feed::Camera(user.id);
            tiles.iter().all(|tile| tile.feed != camera)
        });
        let chips = match hidden.count() + missing {
            0 => 0.0,
            count if count <= FEW => CHIPS,
            _ => MANY_CHIPS,
        };
        let (width, height) = self.viewer.room.unwrap_or(USUAL_ROOM);
        let (width, height) = (width - 2.0 * 16.0, height * STAGE_SHARE - AROUND - chips);
        let focused = self
            .viewer
            .focused
            .and_then(|focused| tiles.iter().position(|tile| tile.feed == focused))
            .map(|index| tiles.remove(index));
        let Some(mut focused) = focused else {
            let size = largest_tile(tiles.len(), (width, height));
            for tile in &mut tiles {
                tile.size = size;
            }
            return Some(Scene {
                focused: None,
                tiles,
                chips,
            });
        };
        let mut tall = match focused.feed {
            Feed::Stream(_) => height - CONTROLS,
            Feed::Camera(_) => height,
        };
        let strip = STRIP.1 + GAP;
        if tall - strip < LOWEST {
            tiles.clear();
        }
        if !tiles.is_empty() {
            tall -= strip;
        }
        for tile in &mut tiles {
            tile.size = STRIP;
        }
        focused.size = (width, tall.max(SMALLEST.1));
        Some(Scene {
            focused: Some(focused),
            tiles,
            chips,
        })
    }

    pub fn full_screen(&self) -> Option<Tile> {
        self.viewer
            .full_screen
            .then(|| self.scene()?.focused)
            .flatten()
    }

    pub fn picture(&self, feed: Feed) -> Option<NativeSurface> {
        self.viewer.wall.picture(feed)
    }

    fn feeds_on_screen(&self, scale: f32) -> BTreeMap<Feed, f64> {
        let covered = self
            .client()
            .is_none_or(|client| client.settings.is_some() || client.is_locked());
        let Some(scene) = self.scene().filter(|_| !covered) else {
            return BTreeMap::new();
        };
        let wanted = |tile: &Tile| {
            let size = self.viewer.measured.get(&tile.feed).unwrap_or(&tile.size);
            let watchable = !matches!(tile.showing, Showing::Over(_));
            watchable.then(|| (tile.feed, pixels(*size, scale)))
        };
        if self.viewer.full_screen {
            return scene.focused.iter().filter_map(wanted).collect();
        }
        scene
            .focused
            .iter()
            .chain(&scene.tiles)
            .filter(|tile| !self.viewer.scrolled_away.contains(&tile.feed))
            .filter_map(wanted)
            .collect()
    }

    pub(super) fn update_video(&mut self, tx: &mut Tx) -> bool {
        let feeds = if tx.window_visible() {
            self.feeds_on_screen(tx.scale())
        } else {
            BTreeMap::new()
        };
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
        if self.viewer.full_screen && self.full_screen().is_none() {
            self.viewer.full_screen = false;
        }
        if self.viewer.window_full != self.viewer.full_screen {
            self.viewer.window_full = self.viewer.full_screen;
            tx.set_full_screen(self.viewer.full_screen);
        }
        let news = self.viewer.wall.news();
        std::mem::replace(&mut self.viewer.news, news) != news
    }

    pub fn measure_room(&mut self, width: f32, height: f32) {
        self.viewer.room = Some((width, height));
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
        self.viewer.full_screen = false;
    }

    pub fn toggle_full_screen(&mut self, feed: Feed) {
        self.viewer.measured.clear();
        self.viewer.focused = Some(feed);
        self.viewer.full_screen = !self.viewer.full_screen;
    }

    pub(super) fn leave_full_screen(&mut self) -> bool {
        self.viewer.measured.clear();
        std::mem::take(&mut self.viewer.full_screen)
    }

    pub fn watch_stream(&mut self, channel: ChannelId, user: UserId) {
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
        if matches!(self.viewer.focused, Some(Feed::Stream(_))) {
            self.viewer.focused = None;
        }
        self.viewer.full_screen = false;
    }

    pub(super) fn close_video(&mut self) {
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

#[cfg(test)]
mod tests;
