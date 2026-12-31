use discidium_core::model::UserId;
use discidium_core::voice::{Camera, Status};
use discidium_core::{Feed, StreamStage};
use rune::LiveText;

use super::*;
use crate::snapshot::{ChannelLook, VoiceUser, channel_look};

pub const GAP: f32 = 8.0;
pub const TOP: f32 = 56.0;
pub const BOTTOM: f32 = 68.0;
pub const AWAY: f32 = 44.0;
pub const PORTRAIT: f32 = 80.0;
pub const ROOM_FOR_BOTH: f32 = 720.0;
const WIDE: f32 = 16.0 / 9.0;
const STRIP: (f32, f32) = (144.0, 81.0);
const NARROWEST_STRIP: f32 = 96.0;
const SMALLEST: (f32, f32) = (160.0, 90.0);
const LOWEST: f32 = 140.0;
const MOST_COLUMNS: u16 = 8;
const USUAL_ROOM: (f32, f32) = (880.0, 720.0);
const DIRECT: f32 = 0.45;
const DIRECT_WITH_VIDEO: f32 = 0.7;
const DIRECT_LOWEST: f32 = 220.0;
const STILL: f64 = 3.0;
const GONE: f64 = 0.4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Showing {
    Face,
    Ringing,
    Offered,
    Loading,
    Playing,
    Paused,
    Over(StreamStage),
}

impl Showing {
    pub const fn is_video(self) -> bool {
        matches!(self, Self::Loading | Self::Playing | Self::Paused)
    }
}

#[derive(Clone, Debug)]
pub struct Tile {
    pub feed: Feed,
    pub user: UserId,
    pub name: String,
    pub initials: String,
    pub portrait: Option<String>,
    pub avatar: Option<String>,
    pub muted: bool,
    pub deafened: bool,
    pub live: bool,
    pub showing: Showing,
    pub size: (f32, f32),
}

impl Tile {
    fn new(feed: Feed, user: &VoiceUser, showing: Showing) -> Self {
        let stream = matches!(feed, Feed::Stream(_));
        Self {
            feed,
            user: user.id,
            name: user.name.clone(),
            initials: user.initials.clone(),
            portrait: user.portrait.clone(),
            avatar: user.avatar.clone(),
            muted: user.muted && !stream,
            deafened: user.deafened && !stream,
            live: stream,
            showing,
            size: STRIP,
        }
    }

    fn stream(owner: UserId, name: &str, showing: Showing) -> Self {
        Self {
            feed: Feed::Stream(owner),
            user: owner,
            name: name.to_owned(),
            initials: String::new(),
            portrait: None,
            avatar: None,
            muted: false,
            deafened: false,
            live: true,
            showing,
            size: STRIP,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub focused: Option<Tile>,
    pub tiles: Vec<Tile>,
    pub away: Vec<VoiceUser>,
    pub height: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Microphone,
    Speakers,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spotted {
    Panel,
    Stage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceMenu {
    pub device: Device,
    pub from: Spotted,
}

pub struct CallScreen {
    pub devices: Option<DeviceMenu>,
    pub ping: Popover,
    pub controls: bool,
    pub debug_connection: bool,
    last_stats: Option<Instant>,
    page: Option<f32>,
    room: Option<(f32, f32)>,
    shown: Option<ChannelId>,
    awake: bool,
    keyboard: bool,
    moved: f64,
    line: Option<(SessionId, ChannelId)>,
    pub(super) since: Option<Instant>,
    clock: LiveText,
}

impl Default for CallScreen {
    fn default() -> Self {
        Self {
            devices: None,
            ping: Popover::Closed,
            controls: false,
            debug_connection: false,
            last_stats: None,
            page: None,
            room: None,
            shown: None,
            awake: false,
            keyboard: false,
            moved: 0.0,
            line: None,
            since: None,
            clock: LiveText::new(""),
        }
    }
}

impl CallScreen {
    pub const fn is_visible(&self) -> bool {
        self.shown.is_some()
    }

    pub const fn is_awake(&self) -> bool {
        self.awake
    }

    pub const fn clock(&self) -> &LiveText {
        &self.clock
    }

    fn is_held(&self) -> bool {
        let choosing = self.devices.is_some_and(|menu| menu.from == Spotted::Stage);
        choosing || self.keyboard
    }
}

struct Gathering<'a> {
    client: &'a ClientScreen,
    channel: ChannelId,
    private: bool,
    people: &'a [VoiceUser],
    ringing: &'a [VoiceUser],
    away: &'a [VoiceUser],
}

fn fit(width: f32, height: f32) -> (f32, f32) {
    let width = width.min(height * WIDE).floor();
    (width, (width / WIDE).floor())
}

fn largest_tile(count: usize, (width, height): (f32, f32)) -> (f32, f32) {
    let count = u16::try_from(count).unwrap_or(u16::MAX);
    let best = (1..=count.min(MOST_COLUMNS))
        .map(|columns| {
            let rows = count.div_ceil(columns);
            let share =
                |room: f32, parts: u16| (room - GAP * f32::from(parts - 1)) / f32::from(parts);
            fit(share(width, columns), share(height, rows)).0
        })
        .fold(SMALLEST.0, f32::max);
    fit(best, f32::INFINITY)
}

fn strip_tile(count: usize, width: f32) -> (f32, f32) {
    let count = f32::from(u16::try_from(count.max(1)).unwrap_or(u16::MAX));
    let share = (width - GAP * (count - 1.0)) / count;
    fit(share.clamp(NARROWEST_STRIP, STRIP.0), f32::INFINITY)
}

impl State {
    fn call_room(&self) -> Option<Gathering<'_>> {
        let call = self.call_here()?;
        let client = self.client()?;
        if client.channel != Some(call.channel) {
            return None;
        }
        if call.guild.is_some() {
            let mut channels = client.snapshot.channels.iter();
            let item = channels.find(|channel| channel.id == call.channel)?;
            return Some(Gathering {
                client,
                channel: item.id,
                private: false,
                people: &item.voice,
                ringing: &[],
                away: &[],
            });
        }
        let shown = client.snapshot.channel.as_ref()?;
        if shown.id != call.channel {
            return None;
        }
        let known = shown.call.as_ref();
        Some(Gathering {
            client,
            channel: shown.id,
            private: true,
            people: known.map_or(&[], |call| call.people.as_slice()),
            ringing: known.map_or(&[], |call| call.ringing.as_slice()),
            away: known.map_or(&[], |call| call.away.as_slice()),
        })
    }

    fn showing(&self, client: &ClientScreen, feed: Feed) -> Showing {
        let playing = if self.picture(feed).is_some() {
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

    fn cast(&self, gathering: &Gathering<'_>) -> Vec<Tile> {
        let Gathering {
            client,
            channel,
            people,
            ringing,
            ..
        } = gathering;
        let video = client.session.capabilities().video;
        let room = video::Room {
            channel: *channel,
            open: true,
        };
        let owner = client.session.stream().map(|stream| stream.owner);
        let mut tiles: Vec<Tile> = owner
            .filter(|_| video)
            .map(|owner| {
                let feed = Feed::Stream(owner);
                let showing = self.showing(client, feed);
                people.iter().find(|user| user.id == owner).map_or_else(
                    || Tile::stream(owner, "The stream", showing),
                    |user| Tile::new(feed, user, showing),
                )
            })
            .into_iter()
            .collect();
        if video
            && self.broadcast.active(broadcast::Kind::Screen)
            && let Some(me) = &client.snapshot.me
        {
            let mut tile = Tile::stream(me.id, &me.name, Showing::Playing);
            tile.live = client
                .session
                .broadcast()
                .is_some_and(|stream| stream.stage == StreamStage::Live);
            tiles.push(tile);
        }
        let offers = |user: &&VoiceUser| owner != Some(user.id) && self.can_watch(room, user);
        let offered = people.iter().filter(offers);
        tiles.extend(offered.map(|user| Tile::new(Feed::Stream(user.id), user, Showing::Offered)));
        let first_person = tiles.len();
        for user in *people {
            let feed = Feed::Camera(user.id);
            let mine = Self::is_me(client, user.id);
            let filmed = video
                && if mine {
                    self.broadcast.active(broadcast::Kind::Camera)
                } else {
                    user.camera
                };
            let showing = if filmed {
                self.showing(client, feed)
            } else {
                Showing::Face
            };
            let mut tile = Tile::new(feed, user, showing);
            tile.live = !mine && user.streaming && !offers(&user) && owner != Some(user.id);
            tiles.push(tile);
        }
        tiles.extend(
            ringing
                .iter()
                .map(|user| Tile::new(Feed::Camera(user.id), user, Showing::Ringing)),
        );
        if gathering.private
            && let Some(participants) = tiles.get_mut(first_person..)
        {
            participants.sort_unstable_by_key(|tile| (!Self::is_me(client, tile.user), tile.user));
        }
        tiles
    }

    pub fn scene(&self) -> Option<Scene> {
        self.call_room().map(|room| self.layout_scene(&room))
    }

    fn layout_scene(&self, gathering: &Gathering<'_>) -> Scene {
        let mut tiles = self.cast(gathering);
        let focused = self
            .viewer
            .focused
            .and_then(|focused| tiles.iter().position(|tile| tile.feed == focused))
            .map(|index| tiles.remove(index));
        let (width, height) = self.call_screen.room.unwrap_or(USUAL_ROOM);
        let full = self.is_full_screen();
        if full && let Some(mut focused) = focused {
            focused.size = (width, height);
            return Scene {
                focused: Some(focused),
                ..Scene::default()
            };
        }
        let direct = (gathering.private && !full).then(|| {
            let video = tiles
                .iter()
                .chain(&focused)
                .any(|tile| tile.showing.is_video());
            let share = if video { DIRECT_WITH_VIDEO } else { DIRECT };
            (height * share).max(DIRECT_LOWEST).floor()
        });
        let chips = if gathering.away.is_empty() { 0.0 } else { AWAY };
        let (width, height) = (
            width - 2.0 * GAP,
            direct.map_or(height - TOP, |height| height - GAP) - BOTTOM - chips,
        );
        let strip = strip_tile(tiles.len(), width);
        let focused = focused.map(|mut focused| {
            let mut tall = height;
            if tall - strip.1 - GAP < LOWEST {
                tiles.clear();
            }
            if !tiles.is_empty() {
                tall -= strip.1 + GAP;
            }
            let tall = tall.max(SMALLEST.1);
            focused.size = if focused.showing == Showing::Face {
                fit(width, tall)
            } else {
                (width, tall)
            };
            focused
        });
        let size = if focused.is_some() {
            strip
        } else {
            largest_tile(tiles.len(), (width, height))
        };
        for tile in &mut tiles {
            tile.size = size;
        }
        Scene {
            focused,
            tiles,
            away: gathering.away.to_vec(),
            height: direct,
        }
    }

    pub fn measure_room(&mut self, width: f32, height: f32) {
        self.call_screen.room = Some((width, height));
    }

    pub fn measure_page(&mut self, width: f32) {
        self.call_screen.page = Some(width);
    }

    pub(super) fn chat_covers_stage(&self) -> bool {
        let narrow = self
            .call_screen
            .page
            .is_some_and(|width| width < ROOM_FOR_BOTH);
        narrow
            && !self.is_full_screen()
            && self
                .client()
                .is_some_and(|client| client.search().is_some() || client.shows_voice_chat())
    }

    pub fn stir(&mut self, tx: &mut Tx) {
        self.call_screen.moved = tx.clock();
        if self.call_screen.awake {
            tx.live_only();
        } else {
            self.call_screen.awake = true;
        }
    }

    pub fn pointer_left_stage(&mut self, tx: &mut Tx) {
        self.call_screen.moved = tx.clock() - STILL + GONE;
        tx.live_only();
        tx.request_poll();
    }

    pub fn keyboard_on_stage(&mut self, inside: bool, tx: &mut Tx) {
        self.call_screen.keyboard = inside && tx.focus_visible();
        if self.call_screen.keyboard {
            self.call_screen.awake = true;
        }
        self.call_screen.moved = tx.clock();
    }

    fn dim_stage(&mut self, shown: Option<ChannelId>, tx: &mut Tx) -> bool {
        let now = tx.clock();
        let stage = &mut self.call_screen;
        if stage.shown != shown {
            stage.shown = shown;
            stage.moved = now;
            stage.keyboard = false;
            stage.awake = shown.is_some();
            return true;
        }
        if shown.is_none() || !stage.awake {
            return false;
        }
        if stage.is_held() || self.talk.held() {
            stage.moved = now;
            return false;
        }
        let left = stage.moved + STILL - now;
        if left <= 0.0 {
            stage.awake = false;
            return true;
        }
        tx.wake_after(Duration::from_secs_f64(left));
        false
    }

    fn time_call(&mut self, tx: &mut Tx) {
        let call = self
            .call()
            .map(|(client, call)| ((client.session.id(), call.channel), call));
        let line = call.as_ref().map(|(line, _)| *line);
        if self.call_screen.line != line {
            self.call_screen.line = line;
            self.call_screen.ping = Popover::Closed;
            self.call_screen.controls = false;
            self.call_screen.since = None;
            self.call_screen.clock.set("");
        }
        self.call_screen.last_stats = call
            .as_ref()
            .and_then(|(_, call)| call.stats.map(|stats| stats.at));
        let connected = call.is_some_and(|(_, call)| call.status == Status::Connected);
        if connected && self.call_screen.since.is_none() {
            self.call_screen.since = Some(Instant::now());
        }
        let Some(since) = self.call_screen.since else {
            return;
        };
        let gone = self.client().is_none_or(ClientScreen::is_locked);
        if gone || self.is_full_screen() || !tx.window_visible() {
            return;
        }
        let elapsed = since.elapsed();
        self.call_screen
            .clock
            .set(crate::format::call_time(elapsed.as_secs()));
        let rest = Duration::from_nanos(u64::from(elapsed.subsec_nanos()));
        tx.wake_after(Duration::from_secs(1).saturating_sub(rest));
    }

    pub(super) fn follow_stage(&mut self, tx: &mut Tx) -> bool {
        let room = if tx.window_visible() || self.is_full_screen() {
            self.call_room()
        } else {
            None
        };
        let on_stage = room.is_some();
        let visible = room.filter(|_| tx.window_visible());
        let shown = visible.as_ref().map(|room| room.channel);
        let scene = visible.map(|room| self.layout_scene(&room));
        let mut changed = self.update_video(scene.as_ref(), on_stage, tx);
        let last = self.call_screen.last_stats;
        self.time_call(tx);
        changed |= self.call_screen.ping == Popover::Open && last != self.call_screen.last_stats;
        if let Some(scene) = scene {
            let tiles = scene.tiles.iter().chain(&scene.focused);
            for url in tiles.filter_map(|tile| tile.portrait.as_deref()) {
                changed |= self.images.mix_tint(url);
            }
        }
        changed |= self.dim_stage(shown, tx);
        changed
    }

    pub(super) fn portraits(&self) -> Vec<String> {
        self.call_room()
            .into_iter()
            .flat_map(|room| room.people.iter().chain(room.ringing))
            .filter_map(|user| user.portrait.clone())
            .collect()
    }

    pub fn press_voice_channel(&mut self, channel: ChannelId, clicks: u32) {
        if self.settings.voice.double_click_to_join && clicks == 1 {
            self.select_channel(channel);
        } else {
            self.join_voice(channel);
        }
    }

    pub fn choose_device(&mut self, menu: DeviceMenu) {
        self.call_screen.devices = (self.call_screen.devices != Some(menu)).then_some(menu);
        if self.call_screen.devices.is_some() {
            self.call_screen.ping = Popover::Closed;
            self.list_devices();
        }
    }

    pub fn close_devices(&mut self) {
        self.call_screen.devices = None;
    }

    pub fn open_voice_settings(&mut self) {
        self.call_screen.devices = None;
        self.leave_full_screen();
        self.show_settings(Some(SettingsPage::Voice));
    }

    pub fn open_chat(&mut self, channel: ChannelId) {
        self.select_channel(channel);
        self.show_chat();
    }

    pub(super) fn show_chat(&mut self) {
        if let Some(client) = self.client_mut() {
            client.show_chat();
        }
    }

    pub fn toggle_chat(&mut self) {
        if self.client().is_some_and(ClientScreen::hides_chat) {
            self.show_chat();
        } else {
            self.hide_chat();
        }
    }

    pub(super) fn hide_chat(&mut self) -> bool {
        let Some(client) = self.client_mut() else {
            return false;
        };
        let open = client.channel;
        if open.is_none_or(|channel| !client.voice_chats.remove(&channel)) {
            return false;
        }
        client.composer.focused = false;
        client.emoji = None;
        client.attach_menu = false;
        client.menu = None;
        true
    }
}

impl ClientScreen {
    pub fn shows_voice_chat(&self) -> bool {
        self.channel
            .is_some_and(|channel| self.voice_chats.contains(&channel))
    }

    pub fn hides_chat(&self) -> bool {
        self.channel.is_some_and(|channel| {
            let cache = self.session.cache();
            let voice = cache
                .channel(channel)
                .is_some_and(|channel| channel_look(channel) == ChannelLook::Voice);
            drop(cache);
            voice && !self.voice_chats.contains(&channel)
        })
    }

    pub(super) fn uncover_voice_chat(&mut self) {
        if self.shows_voice_chat() {
            self.panel = None;
            self.refresh();
        }
    }

    pub(super) fn reads(&self, channel: ChannelId) -> bool {
        self.channel == Some(channel) && !self.hides_chat()
    }

    pub(super) fn show_chat(&mut self) {
        let Some(channel) = self.channel.filter(|_| self.hides_chat()) else {
            return;
        };
        self.panel = None;
        self.voice_chats.insert(channel);
        self.pick_reading_place(channel);
        self.composer.focused = true;
        self.refresh();
        if self.online() && self.at_bottom {
            self.session.ack_visible(channel);
        }
        self.load_open_channel();
    }
}

#[cfg(test)]
mod tests;
