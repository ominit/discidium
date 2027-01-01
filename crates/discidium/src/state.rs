use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::convert::Infallible;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use discidium_core::http::WebApp;
use discidium_core::model::gateway::Event;
use discidium_core::model::{Application, ChannelId, GuildId, Id, MessageId};
use discidium_core::net::Transport;
use discidium_core::{
    Account, AccountKind, Cache, ClientEvent, ClientProperties, ConnectionState, Fingerprint, Game,
    Liveness, Session, SessionConfig, SessionId,
};
use discidium_outside::PluginProcess;
use discidium_plugin::{Moment, Reach};
use discidium_replay::{FakeDiscord, Recorder};
use discidium_update::Updates;
use rune::{HourCycle, TextEdit, Tx};
use serde::{Deserialize, Serialize};
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tracing::warn;

use self::accounts::{Kept, Parked, SavedAccount};
use self::unsent::{Keeping, Unsent};
use crate::activity::Activity;
use crate::clock::Today;
use crate::emoji::Purpose;
use crate::games::{self, Games};
use crate::images::{AVATAR_PT, EMOJI_PT, Images};
use crate::markdown::Rendered;
use crate::plugins::{FoundPlugin, Open, PluginAsk, Plugins};
use crate::settings::{Settings, Store};
use crate::snapshot::{self, Lightbox, Place, Snapshot};
use crate::spelling::Spelling;
use crate::switcher::{Errand, Switcher, Target};
use crate::unsent::{Saved, Store as UnsentStore};
use crate::{cookies, keychain, notify, web_app};

pub use code_login::{CodeLogin, CodeStage, CodeUpdate};
pub use password_login::{CaptchaPage, PasswordUpdate, SecondStep, SignIn};
pub use popover::Popover;
pub(crate) use updating::Service as UpdateService;

const NITRO: u8 = 2;
const COUNT_FROM_LEFT: usize = 200;
const WATCHING: Duration = Duration::from_mins(2);
const GOODBYE_WITHIN: Duration = Duration::from_secs(1);

pub type Wake = Arc<dyn Fn() + Send + Sync>;

pub enum Inbox {
    Client {
        session: SessionId,
        event: ClientEvent,
    },
    StoredAccounts(Option<Vec<SavedAccount>>),
    Cached {
        id: discidium_core::model::UserId,
        saved: Option<Box<offline::Saved>>,
    },
    Properties(Box<ClientProperties>),
    OpenChannel {
        session: SessionId,
        channel: ChannelId,
        activation: Option<String>,
    },
    CallAction {
        notice: String,
        action: notify::CallAction,
    },
    CodeLogin {
        attempt: u64,
        update: CodeUpdate,
    },
    PasswordLogin {
        attempt: u64,
        update: PasswordUpdate,
    },
    Captcha {
        attempt: u64,
        url: String,
    },
    ServerIcon(Result<(Vec<u8>, String), String>),
    ServerCaptcha {
        session: SessionId,
        url: String,
    },
    Avatar {
        url: String,
        bytes: Vec<u8>,
    },
    Artwork {
        url: String,
        bytes: Option<Vec<u8>>,
    },
    GameIcon {
        application: Id<Application>,
        url: Result<Option<String>, ()>,
    },
    GameList(Vec<discidium_core::Game>),
    RunningGame(Option<discidium_core::Game>),
    Plugin(PluginAsk),
    PluginsFound(Vec<FoundPlugin>),
    PluginWarnings(u64, Vec<discidium_outside::Warning>),
    Audio(discidium_audio::AudioEvent),
    Picture {
        wanted: pictures::PictureFor,
        picture: Result<discidium_core::Picture, String>,
    },
    Sound {
        url: String,
        download: listening::Download,
    },
    Saved(Result<(), String>),
    AudioDevices(discidium_audio::Devices),
    Unsent {
        session: SessionId,
        saved: Saved,
    },
}

pub struct LoginForm {
    pub method: SignIn,
    pub login: TextEdit,
    pub password: TextEdit,
    pub second: Option<SecondStep>,
    pub captcha: Option<CaptchaPage>,
    pub token: TextEdit,
    pub bot: bool,
    pub error: Option<String>,
    pub code: Option<CodeLogin>,
    attempt: Option<password_login::Attempt>,
    fingerprint: Fingerprint,
}

impl LoginForm {
    fn new(method: SignIn, error: Option<String>) -> Self {
        let mut login = TextEdit::new("");
        login.focused = method == SignIn::Password;
        let mut token = TextEdit::new("").secure();
        token.focused = method == SignIn::Token;
        Self {
            method,
            login,
            password: TextEdit::new("").secure(),
            second: None,
            captcha: None,
            token,
            bot: false,
            error,
            code: None,
            attempt: None,
            fingerprint: Fingerprint::default(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Draft {
    #[default]
    Message,
    Reply {
        id: MessageId,
        author: String,
        ping: bool,
    },
    Edit {
        id: MessageId,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
}

impl Default for Spot {
    fn default() -> Self {
        Self { x: 360.0, y: 160.0 }
    }
}

impl Spot {
    pub fn of(tx: &Tx) -> Self {
        tx.press_point().map_or_else(Self::default, |point| Self {
            x: point.window_x,
            y: point.window_y,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pressed(pub [f32; 4]);

impl Pressed {
    pub fn of(tx: &Tx) -> Self {
        let element = tx.press_point().map(|at| {
            let (left, top) = (at.window_x - at.x, at.window_y - at.y);
            [left, top, at.w, at.h]
        });
        tx.link_rect()
            .or(element)
            .map_or_else(|| Spot::default().into(), Self)
    }
}

impl From<Spot> for Pressed {
    fn from(spot: Spot) -> Self {
        Self([spot.x, spot.y, 0.0, 0.0])
    }
}

impl From<rune::PointerPress> for Spot {
    fn from(press: rune::PointerPress) -> Self {
        Self {
            x: press.x,
            y: press.y,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirm {
    Delete(MessageId),
    EndPoll(MessageId),
    HandOver(ChannelId, discidium_core::model::UserId),
    RemoveFromGroup(ChannelId, discidium_core::model::UserId),
    Leave(GuildId),
    DeleteChannel(ChannelId),
    DeleteRole(GuildId, discidium_core::model::RoleId),
    Block(discidium_core::model::UserId),
    Unfriend(discidium_core::model::UserId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsPage {
    Account,
    Profile,
    Appearance,
    Startup,
    Messages,
    Activity,
    Voice,
    Shortcuts,
    Notifications,
    Plugins,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AccountSource {
    Waiting,
    Provisional,
    Saved,
    Live,
}

pub(crate) enum SidePanel {
    Members,
    Pins,
    Search(search::Search),
}

pub struct ClientScreen {
    pub session: Session,
    pub connection: ConnectionState,
    pub place: Place,
    pub channel: Option<ChannelId>,
    pub composer: TextEdit,
    pub snapshot: Snapshot,
    formatted: snapshot::Formatted,
    pub settings: Option<SettingsPage>,
    pub spot: Spot,
    pub confirm: Option<Confirm>,
    pub files: Vec<files::StagedFile>,
    pub uploading: usize,
    pub history_error: Option<(ChannelId, String)>,
    prefetch: prefetch::Prefetch,
    pub threads: Option<threads::ThreadList>,
    pub at_bottom: bool,
    reading: HashMap<ChannelId, Vec<rune::ScrollAnchor>>,
    last_channels: std::collections::BTreeMap<GuildId, ChannelId>,
    history: history::History,
    pub draft: Draft,
    pub menu: Option<MessageId>,
    pub message_text: Option<message_text::MessageText>,
    pub translate_to: message_text::Language,
    pub translations: std::collections::BTreeMap<MessageId, message_text::Inline>,
    hovered: Option<MessageId>,
    pub every_tool: bool,
    pub pointed_tool: Option<(MessageId, &'static str)>,
    pub pointed_text: Option<usize>,
    pub user_card: Option<user_card::UserCard>,
    pub managing_accounts: bool,
    pub switcher: Option<Switcher>,
    pub revealed: std::collections::BTreeSet<MessageId>,
    pub ballots: HashMap<MessageId, votes::Ballot>,
    pub open_folders: std::collections::BTreeSet<i64>,
    pub rail_seen: std::collections::BTreeSet<discidium_core::RailKey>,
    pub rail_drop: Option<discidium_core::RailDrop>,
    pub voice_chats: std::collections::BTreeSet<ChannelId>,
    drafts: std::collections::BTreeMap<ChannelId, Unsent>,
    polls: std::collections::BTreeMap<ChannelId, polls::PollDraft>,
    returning: Option<last_place::Returning>,
    keeping: Keeping,
    pub voice_note: Option<recording::VoiceNote>,
    pub join: Option<JoinDialog>,
    hold_ack: Option<ChannelId>,
    pub lightbox: Option<Lightbox>,
    pub image_view: lightbox::ImageView,
    pub search_field: TextEdit,
    pub(crate) panel: Option<SidePanel>,
    pub highlight: Option<MessageId>,
    jump: Option<Jump>,
    pub context: Option<ContextTarget>,
    pub profile: Option<profile::OpenProfile>,
    pub emoji: Option<crate::emoji::Panel>,
    pub form: Option<crate::form::Form>,
    pub show_blocked: bool,
    hours: HourCycle,
    pub friends_tab: crate::snapshot::FriendsTab,
    pub friend_field: TextEdit,
    pub friend_search: TextEdit,
    pub group: Option<GroupDialog>,
    pub manage: servers::Manage,
    pub attach_menu: bool,
    pub poll: Option<polls::PollDraft>,
    pub note: Option<notes::NoteEdit>,
    pub profile_edit: Option<profile_edit::ProfileEdit>,
    pub group_edit: Option<group_edit::GroupEdit>,
    shown_age: u64,
    pub revealed_account: bool,
    pub shortcut_capture: Option<shortcuts::Capture>,
    pub open_plugin: Option<String>,
    seen_reactions: std::collections::BTreeSet<MessageId>,
    seen_threads: std::collections::BTreeSet<ChannelId>,
    pub completion: Option<completion::Completion>,
    completion_key: Option<(String, (usize, usize))>,
    completion_dismissed: Option<usize>,
    unread_from: Option<MessageId>,
    caught_up: bool,
    pub notice: Option<String>,
    seen_version: Option<u64>,
    images_due: bool,
    counting_down: bool,
    last_draft: String,
    save_on_connect: bool,
    source: AccountSource,
    shown_at: Instant,
    waiting_for_visit: Option<tokio::sync::oneshot::Sender<ClientProperties>>,
    token: String,
    name: Option<String>,
    picture: Option<String>,
    kept: Option<Kept>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextTarget {
    Guild(GuildId),
    Channel(ChannelId),
    Friend(discidium_core::model::UserId),
    Member(discidium_core::model::UserId),
}

pub struct GroupDialog {
    pub query: TextEdit,
    pub chosen: Vec<discidium_core::model::UserId>,
}

const UNREAD_JUMP_AFTER: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Jump {
    Newest,
    Message { id: MessageId, requested: bool },
    Unread,
}

pub struct JoinDialog {
    pub field: TextEdit,
    pub error: Option<String>,
}

pub enum Screen {
    Starting,
    Login(Box<LoginForm>),
    Client(Box<ClientScreen>),
}

impl Screen {
    fn login_form_mut(&mut self) -> Option<&mut LoginForm> {
        match self {
            Self::Login(form) => Some(form),
            Self::Starting | Self::Client(_) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pictures {
    Off,
    MadeUp,
    Real,
}

pub struct Backend {
    pub runtime: Handle,
    pub wake: Wake,
    pub keychain: bool,
    pub notifications: bool,
    pub activity: Activity,
    pub detect_game: fn(&[Game]) -> Option<Game>,
    pub audio: bool,
    pub pictures: Pictures,
    pub settings: Store,
    pub data_dir: Option<PathBuf>,
    pub replay: Option<Arc<FakeDiscord>>,
    pub recorder: Option<Arc<Recorder>>,
    pub(crate) updates: Option<UpdateService>,
    pub web_app: Option<WebApp>,
    pub plugins: Arc<PluginProcess>,
}

struct PendingSession {
    account: Parked,
    save_on_connect: bool,
}

pub struct State {
    backend: Backend,
    inbox_tx: Sender<Inbox>,
    inbox: Receiver<Inbox>,
    pub screen: Screen,
    pub settings: Settings,
    pub(crate) placement: crate::placement::Placement,
    pub plugins: Plugins,
    pub music: crate::music::Player,
    open_plugin: Open,
    looking_for_plugins: bool,
    plugin_notice: Option<String>,
    to_copy: Option<String>,
    stores: Rc<stores::Stores>,
    pub images: Images,
    pub games: Games,
    title: String,
    scratch: TextEdit,
    behind: Option<Box<ClientScreen>>,
    windows: windows::Windows,
    keychain_writable: bool,
    properties: ClientProperties,
    transport: Option<Transport>,
    liveness: Arc<Liveness>,
    focused: bool,
    last_input: Option<Instant>,
    shift: bool,
    visit: Option<web_app::Pending>,
    awaiting_properties: Option<Vec<PendingSession>>,
    opening: Option<Parked>,
    replacing: Option<Parked>,
    next_save: Instant,
    pub voice: voice::Desk,
    pub talk: talk::Talk,
    viewer: video::Viewer,
    pub broadcast: broadcast::Broadcast,
    pub call_screen: stage::CallScreen,
    pub system_hours: Cell<HourCycle>,
    pub listening: listening::Desk,
    pub updating: updating::Updating,
    pub resizing: Option<u16>,
    pub spelling: Spelling,
    pub field_menu: field_menu::FieldMenu,
    goodbye: Option<mpsc::Sender<Infallible>>,
    goodbyes: mpsc::Receiver<Infallible>,
}

impl State {
    pub fn new(backend: Backend) -> Self {
        Self::build(backend, None)
    }

    fn build(mut backend: Backend, parent: Option<&Self>) -> Self {
        let (inbox_tx, inbox) = channel();
        let windows = windows::Windows::join(parent, &backend, inbox_tx.clone());
        let properties =
            parent.map_or_else(ClientProperties::detect, |state| state.properties.clone());
        let transport = parent.map_or_else(
            || {
                Transport::browser(
                    &Arc::new(cookies::open(
                        backend
                            .data_dir
                            .as_ref()
                            .map(|dir| dir.join("cookies.json")),
                    )),
                    &properties.accept_language(),
                )
                .inspect_err(|error| warn!(%error, "could not set up networking"))
                .ok()
            },
            |state| state.transport.clone(),
        );
        let images = Images::new(
            backend.runtime.clone(),
            Arc::clone(&backend.wake),
            transport
                .clone()
                .filter(|_| backend.pictures != Pictures::Off),
            backend
                .replay
                .as_ref()
                .filter(|_| backend.pictures == Pictures::MadeUp)
                .map(|server| server.pictures_url()),
        );
        let settings =
            parent.map_or_else(|| backend.settings.load(), |state| state.settings.shared());
        for word in &settings.learned_words {
            rune::spell::learn(word);
        }
        let spelling = Spelling::new(Arc::clone(&backend.wake));
        let plugins = plugins::set_up(&backend, transport.clone(), inbox_tx.clone());
        let open_plugin = plugins::opener(Arc::clone(&backend.plugins), backend.runtime.clone());
        let updating = updating::Updating::new(backend.updates.take(), windows.id, &backend.wake);
        let stores = parent.map_or_else(
            || Rc::new(stores::Stores::open(&backend)),
            |state| Rc::clone(&state.stores),
        );
        let (goodbye, goodbyes) = mpsc::channel(1);
        let mut state = Self {
            stores,
            opening: None,
            replacing: None,
            next_save: Instant::now() + Duration::from_secs(5),
            backend,
            inbox_tx,
            inbox,
            screen: Screen::Starting,
            plugins,
            open_plugin,
            music: crate::music::Player::default(),
            looking_for_plugins: false,
            plugin_notice: None,
            to_copy: None,
            settings,
            placement: crate::placement::Placement::default(),
            images,
            games: Games::default(),
            title: String::new(),
            scratch: TextEdit::new(""),
            behind: None,
            windows,
            keychain_writable: parent.is_none_or(|state| state.keychain_writable),
            properties,
            transport: transport.clone(),
            liveness: Arc::default(),
            focused: true,
            last_input: None,
            shift: false,
            visit: parent.and_then(|state| state.visit.clone()),
            awaiting_properties: parent
                .and_then(|state| state.awaiting_properties.as_ref().map(|_| Vec::new())),
            voice: voice::Desk::default(),
            talk: talk::Talk::default(),
            viewer: video::Viewer::default(),
            broadcast: broadcast::Broadcast::default(),
            call_screen: stage::CallScreen::default(),
            system_hours: Cell::new(HourCycle::H24),
            listening: listening::Desk::default(),
            updating,
            resizing: None,
            spelling,
            field_menu: field_menu::FieldMenu::default(),
            goodbye: Some(goodbye),
            goodbyes,
        };
        state.plugins.apply(&state.settings.plugins);
        state.look_for_plugins();
        if parent.is_none()
            && let Some(app) = state.backend.web_app.clone()
            && let Some(transport) = transport
        {
            state.awaiting_properties = Some(Vec::new());
            state.visit = Some(web_app::visit(
                &state.backend.runtime,
                web_app::Visit {
                    app,
                    transport,
                    properties: state.properties.clone(),
                    installation_file: state
                        .backend
                        .data_dir
                        .as_ref()
                        .map(|dir| dir.join("installation")),
                },
            ));
        }
        if let Some(visit) = &state.visit {
            visit.notify(
                &state.backend.runtime,
                state.inbox_tx.clone(),
                Arc::clone(&state.backend.wake),
            );
        }
        if parent.is_some() {
            return state;
        }
        if state.backend.replay.is_some() {
            state.sign_in(AccountKind::User, "replay".to_owned());
        } else if state.backend.keychain {
            keychain::load(state.inbox_tx.clone(), Arc::clone(&state.backend.wake));
        } else {
            state.show_login(None);
        }
        state
    }

    #[cfg(feature = "headless")]
    pub fn replay_server(&self) -> Option<&FakeDiscord> {
        self.backend.replay.as_deref()
    }

    pub fn client(&self) -> Option<&ClientScreen> {
        match &self.screen {
            Screen::Client(client) => Some(client),
            Screen::Starting | Screen::Login(_) => None,
        }
    }

    fn client_mut(&mut self) -> Option<&mut ClientScreen> {
        match &mut self.screen {
            Screen::Client(client) => Some(client),
            Screen::Starting | Screen::Login(_) => None,
        }
    }

    pub fn token_field(&mut self) -> &mut TextEdit {
        match &mut self.screen {
            Screen::Login(form) => &mut form.token,
            Screen::Starting | Screen::Client(_) => &mut self.scratch,
        }
    }

    pub fn composer_field(&mut self) -> &mut TextEdit {
        match &mut self.screen {
            Screen::Client(client) => &mut client.composer,
            Screen::Starting | Screen::Login(_) => &mut self.scratch,
        }
    }

    pub const fn login_form(&self) -> Option<&LoginForm> {
        match &self.screen {
            Screen::Login(form) => Some(form),
            Screen::Starting | Screen::Client(_) => None,
        }
    }

    pub fn login_form_mut(&mut self) -> Option<&mut LoginForm> {
        self.screen.login_form_mut()
    }

    pub fn window_focus(&mut self, focused: bool) {
        self.focused = focused;
        self.liveness.set_focused(focused, unix_ms());
        if focused {
            self.look_for_plugins();
        } else {
            self.push_to_talk(false);
        }
        self.updating.focus(focused);
    }

    fn is_attentive(&self) -> bool {
        self.focused
            && self.last_input.is_some_and(|at| {
                at.elapsed() < WATCHING && self.client().is_some_and(|client| at > client.shown_at)
            })
    }

    pub fn poll(&mut self, tx: &mut Tx) -> bool {
        let mut changed = self.sync_windows();
        while let Ok(message) = self.inbox.try_recv() {
            changed = true;
            self.receive(message);
        }
        changed |= self.previews_ready();
        changed |= self.profile_picture_ready();
        changed |= self.images.cut_faces();
        changed |= self.images.artwork_ready();
        changed |= self.lightbox_changed();
        if self.images.animations.step() {
            tx.wake_after(crate::images::FRAME);
        }
        if let Some(copied) = self.to_copy.take() {
            tx.copy(copied);
        }
        self.open_captcha(tx);
        changed |= self.follow_calls(tx);
        self.open_server_captcha(tx);
        self.show_new_server();
        self.follow_listening();
        self.follow_recording();
        self.keep_unsent(tx);
        self.checkpoint(tx);
        self.rejoin_call();
        for client in self.everyone_mut() {
            changed |= client.keep_returning();
        }
        self.remember_places();
        self.close_audio_when_due(tx);
        changed |= self.sync_talk();
        changed |= self.poll_updates(tx);
        changed |= self.spelling.answered();
        self.finish_field_menu(tx);
        self.check_plugins_ahead();
        changed |= self.poll_broadcast(tx);
        changed |= self.follow_stage(tx);
        changed |= self.end_statuses(tx);
        let input = rune::last_input();
        if input > self.last_input {
            self.last_input = input;
            self.liveness.touch(unix_ms());
        }
        if let Screen::Client(client) = &self.screen
            && client.connection == ConnectionState::Connected
        {
            let backend = &self.backend;
            let transport = self.transport.as_ref();
            self.games.load_list(
                || game_list_source(backend, transport?.clone()),
                &self.backend.runtime,
                self.inbox_tx.clone(),
                Arc::clone(&self.backend.wake),
            );
            self.games.scan_if_due(
                backend.detect_game,
                &self.backend.runtime,
                &self.inbox_tx,
                &self.backend.wake,
                Instant::now(),
            );
            tx.wake_after(games::SCAN_EVERY);
        }
        self.games.tick(unix_ms(), tx);
        self.tick_plugins(tx);
        changed |= self.music.poll(self.settings.show_music, &self.screen, tx);
        let silent = self.settings.silent_typing;
        let hours = self.settings.time_format.hours(self.system_hours.get());
        let attentive = self.is_attentive();
        let own_game = self.settings.share_games && self.games.playing().is_some();
        let Some(client) = self.client_mut() else {
            return changed;
        };
        let mut refreshed = false;
        client.notice_draft(silent);
        if let Some(switcher) = client.switcher.as_mut() {
            changed |= switcher.refresh(&client.session.cache());
            switcher.look_up(&client.session);
        }
        if let Some(panel) = client.emoji.as_mut() {
            changed |= panel.refresh(&client.session.cache());
            if panel.tab == crate::emoji::Tab::Gifs {
                let now = Instant::now();
                if let Some(query) = panel.gifs.typing(&panel.query.text, now) {
                    client.session.load_gifs(query);
                }
                if let Some(due) = panel.gifs.due() {
                    tx.wake_after(due.saturating_duration_since(now));
                }
            }
        }
        client.keep_up(attentive);
        let ends = client.next_unlock();
        let ticked = ends.is_some() || client.counting_down;
        client.counting_down = ends.is_some();
        if let Some(ends) = ends {
            let left = Duration::from_millis(ends.saturating_sub(unix_ms()) + 1);
            tx.wake_after(left.min(Duration::from_secs(1)));
        }
        let retimed = client.hours != hours;
        let stale = client.seen_version != Some(client.session.cache().version()) || retimed;
        client.hours = hours;
        if retimed {
            client.refresh_search();
        }
        let expired = client
            .snapshot
            .typing_expires
            .is_some_and(|until| until <= Instant::now());
        if stale || expired || ticked {
            client.refresh();
            refreshed = true;
            changed = true;
        }
        if let Some(until) = client.snapshot.typing_expires {
            tx.wake_after(until.saturating_duration_since(Instant::now()));
        }
        changed |= client.poll_message_text();
        changed |= client.follow_jump(tx);
        let now = unix_ms();
        changed |= client.tick_profile(own_game, now, tx);
        let age_step = client
            .snapshot
            .age_step(now)
            .or_else(|| client.threads.as_ref().map(|_| 60_000));
        if let Some(step) = age_step {
            tx.wake_after(Duration::from_millis(step - now % step));
            if client.shown_age != now / step {
                client.shown_age = now / step;
                client.refresh();
                changed = true;
            }
        }
        client.keep_lists();
        if client.pins_open()
            && client.online()
            && let Some(channel) = client.channel
            && client.session.cache().pins_need_refresh(channel)
        {
            client.session.load_pins(channel);
        }
        let images_due = std::mem::take(&mut client.images_due);
        if refreshed {
            self.show_plugins_reactions();
        }
        let now = Instant::now();
        let released = self.images.release_failed(now);
        if changed || images_due || released {
            self.request_images();
            changed |= self.images.cut_faces();
            self.update_title(tx);
        }
        if let Some(wait) = self.images.next_release(now) {
            tx.wake_after(wait);
        }
        changed
    }

    fn update_title(&mut self, tx: &mut Tx) {
        let mentions: u32 = self.client().map_or(0, |client| {
            client.snapshot.home_mentions
                + client
                    .snapshot
                    .guilds()
                    .map(|guild| guild.mentions)
                    .sum::<u32>()
        });
        let title = if mentions > 0 {
            format!("({mentions}) Discidium")
        } else {
            "Discidium".to_owned()
        };
        if title != self.title {
            tx.set_title(title.clone());
            self.title = title;
        }
    }

    fn request_composer_images(&mut self) {
        let Screen::Client(client) = &self.screen else {
            return;
        };
        for url in client
            .completion
            .iter()
            .flat_map(|completion| &completion.items)
            .filter_map(|item| item.avatar.as_deref())
        {
            self.images.request(url, AVATAR_PT);
        }
        if client.composer.pills().next().is_none() {
            return;
        }
        for (_, url) in client.mentioned_faces(&client.composer) {
            self.images.request(&url, AVATAR_PT);
            self.images.want_face(&url);
        }
        for emoji in client
            .composer
            .pills()
            .filter_map(|(_, tag)| crate::markdown::Emoji::parse(completion::inside(tag)?))
        {
            self.images.request(&emoji.url(), EMOJI_PT);
        }
    }

    fn request_images(&mut self) {
        let Some(client) = self.client() else {
            return;
        };
        let snapshot = &client.snapshot;
        let pinned = snapshot
            .pins
            .iter()
            .flat_map(|pins| &pins.rows)
            .map(|pin| &pin.content);
        let found = client
            .search()
            .into_iter()
            .flat_map(|search| search.results.hits())
            .map(|hit| &hit.content);
        let bio = snapshot
            .profile
            .iter()
            .filter_map(|profile| profile.bio.as_ref());
        let elsewhere: Vec<&Rendered> = pinned.chain(found).chain(bio).collect();
        let faces: Vec<String> = snapshot
            .channel
            .iter()
            .flat_map(|channel| &channel.messages)
            .map(|message| &message.formatted)
            .chain(elsewhere.iter().copied())
            .flat_map(Rendered::faces)
            .map(str::to_owned)
            .collect();
        let reactors = self.plugins.reaches(&Reach::Reactions);
        let chat: Vec<(String, f32)> = snapshot
            .channel
            .iter()
            .flat_map(|channel| channel.messages.iter().rev())
            .flat_map(|message| message.images(reactors))
            .map(|(url, size)| (url.into_owned(), size))
            .collect();
        let wanted: Vec<(String, f32)> = snapshot
            .me
            .iter()
            .filter_map(|me| me.avatar.clone())
            .chain(
                snapshot
                    .friends
                    .iter()
                    .filter_map(|item| item.tag.as_ref())
                    .chain(
                        snapshot
                            .channels
                            .iter()
                            .filter_map(|item| item.tag.as_ref()),
                    )
                    .chain(snapshot.profile.iter().filter_map(|item| item.tag.as_ref()))
                    .filter_map(|tag| tag.badge.clone()),
            )
            .chain(
                snapshot
                    .channel
                    .iter()
                    .flat_map(|channel| &channel.reaction_choices)
                    .filter_map(|choice| choice.image.clone()),
            )
            .chain(snapshot.guilds().filter_map(|guild| guild.icon.clone()))
            .chain(
                snapshot
                    .channels
                    .iter()
                    .filter_map(|item| item.avatar.clone()),
            )
            .chain(
                snapshot
                    .friends
                    .iter()
                    .filter_map(|item| item.avatar.clone()),
            )
            .chain(
                snapshot
                    .direct
                    .iter()
                    .filter_map(|item| item.avatar.clone()),
            )
            .chain(
                snapshot
                    .channels
                    .iter()
                    .flat_map(|item| &item.voice)
                    .filter_map(|user| user.avatar.clone()),
            )
            .chain(self.call_faces())
            .chain(
                client
                    .switcher
                    .iter()
                    .flat_map(|switcher| &switcher.hits)
                    .filter_map(|hit| hit.avatar.clone()),
            )
            .map(|url| (url, AVATAR_PT))
            .chain(
                self.portraits()
                    .into_iter()
                    .map(|url| (url, stage::PORTRAIT)),
            )
            .chain(elsewhere.iter().copied().flat_map(Rendered::images))
            .chain(
                snapshot
                    .profile
                    .iter()
                    .flat_map(crate::snapshot::ProfileView::images),
            )
            .chain(
                client
                    .lightbox
                    .iter()
                    .map(|lightbox| (lightbox.image.url.clone(), lightbox.image.longest())),
            )
            .chain(
                client
                    .user_card
                    .iter()
                    .filter_map(|card| card.profile.as_ref())
                    .flat_map(crate::snapshot::ProfileView::images),
            )
            .chain(self.account_pictures())
            .collect();
        for (url, size_pt) in chat.into_iter().chain(wanted) {
            self.images.request(&url, size_pt);
        }
        for url in faces {
            self.images.want_face(&url);
        }
        self.request_composer_images();
    }

    fn receive(&mut self, message: Inbox) {
        match message {
            Inbox::StoredAccounts(accounts) => {
                if accounts.is_none() {
                    self.keychain_writable = false;
                }
                let accounts = accounts.unwrap_or_default();
                if accounts.is_empty() && matches!(self.screen, Screen::Starting) {
                    self.show_login(None);
                }
                let mut accounts = accounts.into_iter().map(Parked::from);
                if let Some(first) = accounts.next() {
                    let mut parked = self.windows.parked_mut();
                    for other in accounts {
                        let same = |known: &Parked| {
                            windows::same_account(&known.saved.account, &other.saved.account)
                        };
                        if !same(&first) && !parked.iter().any(same) {
                            parked.push(other);
                        }
                    }
                    drop(parked);
                    self.start_saved(first, None);
                    for index in self.parked_calls() {
                        self.pop_out_account(index);
                    }
                }
            }
            Inbox::Cached { id, saved } => self.cached(id, saved),
            Inbox::Properties(properties) => {
                self.visit = None;
                self.properties = *properties;
                let latest = self.properties.clone();
                for client in self.everyone_mut() {
                    if let Some(waiting) = client.waiting_for_visit.take() {
                        let _ = waiting.send(latest.clone());
                    }
                }
                for pending in self.awaiting_properties.take().unwrap_or_default() {
                    self.start_loaded(pending.account, pending.save_on_connect, None);
                }
                if self.login_form_mut().is_some() {
                    self.request_code();
                    self.resume_password();
                }
            }
            Inbox::Client { session, event } => self.client_event(session, event),
            Inbox::CodeLogin { attempt, update } => self.code_update(attempt, update),
            Inbox::PasswordLogin { attempt, update } => self.password_update(attempt, update),
            Inbox::Captcha { attempt, url } => self.captcha_ready(attempt, url),
            Inbox::ServerIcon(loaded) => self.icon_loaded(loaded),
            Inbox::ServerCaptcha { session, url } => {
                if self
                    .client()
                    .is_some_and(|client| client.session.id() == session)
                {
                    self.server_captcha(url);
                }
            }
            Inbox::CallAction { notice, action } => self.call_action(&notice, action),
            Inbox::OpenChannel {
                session,
                channel,
                activation,
            } => self.open_notification(session, channel, activation),
            Inbox::Avatar { url, bytes } => self.images.loaded(url, bytes),
            Inbox::Artwork { url, bytes } => self.images.artwork_loaded(url, bytes),
            Inbox::GameIcon { application, url } => self.images.game_icon_loaded(application, url),
            Inbox::GameList(games) => self.games.list_loaded(games),
            Inbox::RunningGame(game) => {
                if self.games.observe(game, unix_ms()) && self.settings.share_games {
                    self.report_presence();
                }
            }
            Inbox::Plugin(asked) => self.plugin_asked(asked),
            Inbox::PluginsFound(found) => self.plugins_found(found),
            Inbox::PluginWarnings(check, warnings) => self.updating.warned(check, warnings),
            Inbox::Audio(event) => self.audio_event(event),
            Inbox::Picture { wanted, picture } => self.picture_ready(wanted, picture),
            Inbox::Sound { url, download } => self.sound_loaded(&url, download),
            Inbox::Saved(saved) => self.file_saved(saved),
            Inbox::AudioDevices(devices) => self.voice.devices = devices,
            Inbox::Unsent { session, saved } => self.unsent_loaded(session, saved),
        }
    }

    fn client_event(&mut self, session: SessionId, event: ClientEvent) {
        let Some(client) = self
            .everyone()
            .find(|client| client.session.id() == session)
        else {
            return;
        };
        let foreground = self
            .client()
            .is_some_and(|active| active.session.id() == session);
        if let ClientEvent::Gateway(gateway) = &event
            && let Event::MessageCreate(message) = gateway.as_ref()
            && self.backend.notifications
            && self.settings.desktop_notifications
            && !self.plugins.silences_notifications()
            && !client.is_undisturbed()
            && !(foreground && self.is_attentive() && client.reads(message.channel_id))
        {
            notify::post_message(client, message, &self.images, self.windows.id);
        }
        let arrival = matches!(event, ClientEvent::Connection(ConnectionState::Connected))
            .then(|| self.arrival(session))
            .flatten();
        self.remember_conversations(session, &event);
        self.remember_emoji_uses(session, &event);
        if let ClientEvent::Gateway(gateway) = &event
            && let Event::CallDelete(call) = gateway.as_ref()
        {
            self.end_ring(session, call.channel_id);
        }
        self.call_event(session, &event);
        self.tell_plugins(session, &event);
        if let ClientEvent::Gateway(gateway) = &event
            && matches!(gateway.as_ref(), Event::UserSettingsProtoUpdate(_))
        {
            self.report_presence();
        }
        if !foreground {
            self.background_event(session, &event);
            return;
        }
        if matches!(event, ClientEvent::Connection(ConnectionState::Connected)) {
            self.finish_replacement();
        }
        self.prefetch_finished(&event);
        let Some(client) = self.client_mut() else {
            return;
        };
        let mut renamed = false;
        if let ClientEvent::ProfileSaved { problem } = event {
            self.profile_saved(problem);
            return;
        }
        if matches!(event, ClientEvent::ProfileLoaded { .. }) {
            self.own_profile_loaded();
            return;
        }
        if matches!(event, ClientEvent::NoteLoaded { .. })
            || matches!(&event, ClientEvent::Gateway(gateway) if matches!(gateway.as_ref(), Event::NoteUpdate(_)))
        {
            client.fill_note();
            return;
        }
        if let ClientEvent::PollSent { problem } = event {
            self.poll_sent(problem);
            return;
        }
        if let ClientEvent::ChannelOpened { channel } = &event {
            let channel = *channel;
            self.reveal_channel(channel);
            return;
        }
        if let ClientEvent::RequestFailed { action, error } = &event {
            client.notice = Some(format!("Couldn't {action}: {error}"));
        }
        if let ClientEvent::PersonMessaged {
            user,
            content,
            failure,
        } = &event
        {
            client.person_messaged(*user, content, failure.as_ref());
        }
        client.history_event(&event);
        if matches!(event, ClientEvent::UploadFinished { .. }) {
            client.uploading = client.uploading.saturating_sub(1);
        }
        if let ClientEvent::Gateway(gateway) = &event
            && matches!(gateway.as_ref(), Event::RequiredAction(_))
            && !client.is_locked()
        {
            client.load_open_channel();
        }
        if let ClientEvent::Gateway(gateway) = &event
            && matches!(gateway.as_ref(), Event::UserUpdate(_))
        {
            renamed = client.learn_face();
        }
        if let ClientEvent::Gateway(gateway) = &event
            && let Event::ChannelDelete(gone) | Event::ThreadDelete(gone) = gateway.as_ref()
        {
            client.channel_gone(gone.id);
        }
        if let ClientEvent::Server(event) = &event {
            client.server_event(event);
        }
        client.receive_search(&event);
        if let ClientEvent::GifsLoaded { query, results } = &event
            && let Some(panel) = &mut client.emoji
        {
            panel.gifs.receive(query, results);
        }
        if matches!(&event, ClientEvent::FavoriteGifsChanged)
            || matches!(&event, ClientEvent::Gateway(gateway) if matches!(gateway.as_ref(), Event::UserSettingsProtoUpdate(_)))
        {
            client.show_favorite_gifs();
        }
        if matches!(
            event,
            ClientEvent::EmojiUsesChanged | ClientEvent::StickerPacksLoaded
        ) && let Some(panel) = &mut client.emoji
        {
            panel.forget();
        }
        if matches!(event, ClientEvent::ConversationsRestored) {
            client.conversations_restored();
        }
        if let ClientEvent::FormOpened(form) = &event {
            client.open_modal(Arc::clone(form));
        }
        if matches!(event, ClientEvent::CommandsLoaded { .. }) {
            client.completion_key = None;
        }

        let ClientEvent::Connection(connection) = event else {
            if renamed {
                self.save_accounts();
            }
            return;
        };
        let mut remember = false;
        client.connection = connection.clone();
        match &connection {
            ConnectionState::Connected => {
                client.pick_up(arrival);
                client.load_open_channel();
                if client.pins_open()
                    && let Some(channel) = client.channel
                {
                    client.session.load_pins(channel);
                }
                if let Some(profile) = &client.profile {
                    let here = client.guild_here(&client.session.cache());
                    client.session.load_profile(profile.user, here);
                }
                if let Some(note) = &client.note {
                    client.session.load_note(note.user);
                }
                for &thread in &client.seen_threads {
                    client.session.load_latest_reply(thread);
                }
                remember = client.learn_face() || std::mem::take(&mut client.save_on_connect);
            }
            ConnectionState::Failed { reason }
                if client.source == AccountSource::Waiting
                    || client.session.credentials_rejected() =>
            {
                let reason = reason.clone();
                if client.session.credentials_rejected() {
                    let id = client.session.cache().me().map(|me| me.id);
                    if let Some(id) = id {
                        self.forget_cached(id);
                    }
                    self.images.set_cache(None);
                }
                self.show_login(Some(reason));
                self.save_accounts();
                return;
            }

            ConnectionState::Failed { .. }
            | ConnectionState::Connecting
            | ConnectionState::Reconnecting { .. } => {}
        }
        let connected = connection == ConnectionState::Connected;
        self.images.set_online(connected);
        if remember {
            self.save_accounts();
        }
        if connected {
            self.cache_images();
            self.images.reconnected();
            self.load_unsent(session);
            self.report_presence();
        }
    }

    pub fn login(&mut self) {
        if let Some(form) = self.login_form()
            && form.method == SignIn::Password
        {
            if form.second.is_some() {
                self.submit_second_factor();
            } else {
                self.submit_password();
            }
            return;
        }
        let Some(form) = self.login_form_mut() else {
            return;
        };
        let token = form.token.text.trim().to_owned();
        if token.is_empty() {
            form.error = Some("Paste a token first.".to_owned());
            return;
        }
        let kind = if form.bot {
            AccountKind::Bot
        } else {
            AccountKind::User
        };
        self.sign_in(kind, token);
    }

    fn sign_in(&mut self, kind: AccountKind, token: String) {
        let account = Account { kind, token };
        let known = self
            .windows
            .parked()
            .iter()
            .enumerate()
            .find_map(|(index, other)| {
                let saved = &other.saved.account;
                windows::same_account(saved, &account).then_some((index, saved == &account))
            });
        if let Some((index, unchanged)) = known {
            if unchanged {
                self.switch_account(index);
                return;
            }
            self.replacing = self.windows.take(index);
        } else if self.windows.focus_other(&account)
            || self
                .behind
                .as_ref()
                .is_some_and(|client| windows::same_account(&client.account().account, &account))
        {
            if self.behind.is_some() {
                self.cancel_add_account();
            }
            return;
        }
        self.start_loaded(
            SavedAccount {
                account,
                name: None,
                picture: None,
            }
            .into(),
            true,
            None,
        );
    }

    pub fn toggle_bot(&mut self) {
        if let Some(form) = self.login_form_mut() {
            form.bot = !form.bot;
        }
    }

    fn start_loaded(
        &mut self,
        account: Parked,
        save_on_connect: bool,
        mut cached: Option<Box<offline::Saved>>,
    ) {
        if cached.is_none()
            && let Some(waiting) = &mut self.awaiting_properties
        {
            waiting.push(PendingSession {
                account,
                save_on_connect,
            });
            self.screen = Screen::Starting;
            self.track_accounts();
            return;
        }
        let Parked {
            saved:
                SavedAccount {
                    account,
                    name,
                    picture,
                },
            kept,
        } = account;
        let token = account.token.clone();
        let kind = account.kind;
        let mut config = SessionConfig::new(account);
        config.properties = self.properties.clone();
        if kind == AccountKind::User {
            config.transport.clone_from(&self.transport);
        }
        config.liveness = Arc::clone(&self.liveness);
        config.goodbye.clone_from(&self.goodbye);
        config.middleware = self.plugins.layers();
        if let Some(recorder) = &self.backend.recorder {
            config.tap = Some(Arc::clone(recorder) as _);
        }
        if let Some(replay) = &self.backend.replay {
            config.endpoints.api = replay.api_url();
            config.endpoints.gateway = replay.gateway_url();
            config.compress = false;
        }
        let known_id = Arc::new(std::sync::OnceLock::new());
        config.solve_captcha = Some(self.server_captcha_solver(Arc::clone(&known_id)));
        let (waiting_for_visit, pending) = self
            .awaiting_properties
            .as_ref()
            .map(|_| tokio::sync::oneshot::channel())
            .unzip();
        let started = {
            let _entered = self.backend.runtime.enter();
            let cache = cached
                .as_mut()
                .map(|saved| saved.take_cache())
                .unwrap_or_default();
            Session::start_with_cache(config, cache, pending)
        };
        let session = match started {
            Ok(session) => session,
            Err(error) => {
                if !save_on_connect {
                    self.windows.parked_mut().push(Parked {
                        saved: SavedAccount {
                            account: Account { kind, token },
                            name,
                            picture,
                        },
                        kept,
                    });
                }
                self.show_login(Some(error.to_string()));
                self.track_accounts();
                return;
            }
        };
        self.show_video(&session);
        let mut events = session.subscribe();
        let inbox = self.inbox_tx.clone();
        let wake = Arc::clone(&self.backend.wake);
        let id = session.id();
        let _ = known_id.set(id);
        self.backend.runtime.spawn(async move {
            while let Some(event) = events.recv().await {
                if inbox.send(Inbox::Client { session: id, event }).is_err() {
                    return;
                }
                wake();
            }
        });
        let mut client = ClientScreen {
            waiting_for_visit,
            session,
            connection: ConnectionState::Connecting,
            place: Place::Home,
            channel: None,
            composer: TextEdit::new(""),
            snapshot: Snapshot::default(),
            formatted: snapshot::Formatted::default(),
            settings: None,
            spot: Spot::default(),
            confirm: None,
            files: Vec::new(),
            uploading: 0,
            history_error: None,
            prefetch: prefetch::Prefetch::default(),
            threads: None,
            at_bottom: true,
            reading: HashMap::new(),
            last_channels: std::collections::BTreeMap::new(),
            history: history::History::default(),
            draft: Draft::Message,
            menu: None,
            message_text: None,
            translations: std::collections::BTreeMap::new(),
            translate_to: message_text::language(&self.properties.system_locale),
            hovered: None,
            every_tool: false,
            pointed_tool: None,
            pointed_text: None,
            user_card: None,
            managing_accounts: false,
            switcher: None,
            revealed: std::collections::BTreeSet::new(),
            ballots: HashMap::new(),
            open_folders: std::collections::BTreeSet::new(),
            rail_seen: std::collections::BTreeSet::new(),
            rail_drop: None,
            voice_chats: std::collections::BTreeSet::new(),
            drafts: std::collections::BTreeMap::new(),
            polls: std::collections::BTreeMap::new(),
            returning: None,
            keeping: Keeping::default(),
            voice_note: None,

            join: None,
            hold_ack: None,
            lightbox: None,
            image_view: lightbox::ImageView::default(),
            search_field: TextEdit::new(""),
            panel: None,
            highlight: None,
            jump: None,
            context: None,
            profile: None,
            emoji: None,
            form: None,
            show_blocked: false,
            hours: HourCycle::H24,

            friends_tab: crate::snapshot::FriendsTab::default(),
            friend_field: TextEdit::new(""),
            friend_search: TextEdit::new(""),
            group: None,
            manage: servers::Manage::default(),
            attach_menu: false,
            poll: None,
            note: None,
            profile_edit: None,
            group_edit: None,
            shown_age: 0,
            revealed_account: false,
            shortcut_capture: None,
            open_plugin: None,
            seen_reactions: std::collections::BTreeSet::new(),
            seen_threads: std::collections::BTreeSet::new(),

            completion: None,
            completion_key: None,
            completion_dismissed: None,

            unread_from: None,
            caught_up: false,

            notice: self.plugin_notice.take(),
            seen_version: None,
            images_due: false,
            counting_down: false,
            last_draft: String::new(),
            save_on_connect,
            source: AccountSource::Waiting,
            shown_at: Instant::now(),
            token,
            name,
            picture,
            kept,
        };
        if let Some(previous) = self.set_current_aside() {
            self.windows.parked_mut().push(previous);
        }
        let restored = cached.is_some();
        if let Some(saved) = cached {
            saved.restore(&mut client);
        }
        self.screen = Screen::Client(Box::new(client));
        self.track_accounts();
        if restored {
            self.show_saved(id);
        }
    }

    pub fn quit(&mut self) {
        if self.goodbye.is_none() {
            return;
        }
        self.broadcast = broadcast::Broadcast::default();
        self.placement.save();
        self.save_unsent();
        self.save_cached();
        self.images.finish_cache();
        self.remember_places();
        self.remember_call();
        self.updating.closing(self.windows.id);
        let last = self.release_window();
        self.music.clear();
        self.plugins.quit();
        if last {
            self.stores
                .calls
                .borrow()
                .save(self.backend.data_dir.as_deref());
            self.backend.plugins.close();
        }
        if let Some((client, _)) = self.call() {
            client.session.leave_call();
        }
        if last && let Some(store) = &self.stores.offline {
            store.finish();
        }
        self.goodbye = None;
        self.behind = None;
        self.screen = Screen::Starting;
        let goodbyes = self.goodbyes.recv();
        let said = self
            .backend
            .runtime
            .block_on(async { tokio::time::timeout(GOODBYE_WITHIN, goodbyes).await });
        if said.is_err() {
            warn!("quit before Discord was told");
        }
        if let Some(unsent) = &self.stores.unsent {
            unsent.finish();
        }
        self.updating.finish_quitting();
    }
}

impl ClientScreen {
    fn message_limit(&self) -> usize {
        let nitro = self
            .session
            .cache()
            .me()
            .is_some_and(|me| me.premium_type == Some(NITRO));
        if nitro { 4000 } else { 2000 }
    }

    fn characters_over(&self, content: &str) -> usize {
        content.chars().count().saturating_sub(self.message_limit())
    }

    pub fn characters_left(&self) -> Option<i64> {
        let limit = self.message_limit();
        let used = completion::expand_pills(&self.composer).chars().count();
        if used + COUNT_FROM_LEFT < limit {
            return None;
        }
        i64::try_from(limit)
            .ok()?
            .checked_sub(i64::try_from(used).ok()?)
    }

    pub fn is_locked(&self) -> bool {
        self.session.cache().required_action().is_some()
    }

    pub fn message(&self, id: MessageId) -> Option<&crate::snapshot::MessageItem> {
        self.snapshot
            .channel
            .as_ref()?
            .messages
            .iter()
            .find(|message| message.id == id)
    }

    pub fn today(&self) -> Today {
        Today::now(self.hours)
    }

    fn keep_up(&mut self, attentive: bool) {
        let Some(channel) = self.channel else {
            return;
        };
        if self.connection != ConnectionState::Connected
            || self.hold_ack == Some(channel)
            || self.is_locked()
            || self.hides_chat()
        {
            return;
        }
        if attentive && self.at_bottom && self.session.ack_visible(channel) {
            self.caught_up = true;
            return;
        }
        if !self.caught_up && self.unread_from.is_some() {
            return;
        }
        let unread = self.session.cache().unread_since(channel);
        if unread.is_some() {
            self.unread_from = unread;
            self.caught_up = false;
        }
    }

    pub fn refresh(&mut self) {
        if let Place::Guild(guild) = self.place
            && self.session.cache().guild(guild).is_none()
        {
            self.leave_channel();
            self.place = Place::Home;
        }
        let cache = self.session.cache();
        let version = cache.version();
        let today = self.today();
        let focus = snapshot::Focus {
            unread_from: self.unread_from,
            profile: self.profile.as_ref().map(|open| open.user),
            pins: self.pins_open(),
            show_blocked: self.show_blocked,
            ..snapshot::Focus::at(self.place, self.channel)
        };
        let snapshot =
            self.formatted
                .build(&cache, &focus, Instant::now(), &today, &mut self.snapshot);
        if let Some(card) = &mut self.user_card {
            card.profile = snapshot::own_profile(&cache, &today);
        }
        drop(cache);
        self.seen_version = Some(version);
        self.snapshot = snapshot;
        self.check_message_text();
        self.refresh_threads();
        self.images_due = true;
    }

    pub(super) fn leave_channel(&mut self) {
        self.threads = None;
        self.panel = None;
        self.message_text = None;
        self.translations.clear();
        self.keep_landing();
        self.returning = None;
        let Some(previous) = self.channel.take() else {
            return;
        };
        self.put_down_poll();
        let mut unsent = self.put_down();
        if matches!(unsent.draft, Draft::Edit { .. }) {
            unsent.text = TextEdit::default();
            unsent.draft = Draft::Message;
        }
        if !unsent.is_empty() {
            self.drafts.insert(previous, unsent);
        }
    }

    fn open(&mut self, channel: ChannelId) {
        self.keep_landing();
        if self.channel == Some(channel) {
            self.threads = None;
            self.settings = None;
            self.composer.focused = !self.hides_chat();
            self.load_open_channel();
            return;
        }
        self.show(channel);
        if self.connection == ConnectionState::Connected && self.composer.focused && self.at_bottom
        {
            self.session.ack_visible(channel);
        }
    }

    fn show(&mut self, channel: ChannelId) {
        self.leave_channel();
        self.show_blocked = false;
        self.seen_reactions.clear();
        self.seen_threads.clear();
        self.emoji = None;
        self.attach_menu = false;
        self.ballots.clear();
        self.settings = None;
        self.menu = None;
        self.confirm = None;
        self.hide_profile();
        self.group_edit = None;
        self.history_error = None;
        self.channel = Some(channel);
        if let Place::Guild(guild) = self.place {
            self.last_channels.insert(guild, channel);
        }
        self.pick_reading_place(channel);
        self.highlight = None;
        self.hold_ack = None;

        let unsent = self.drafts.remove(&channel).unwrap_or_default();
        self.take_up(unsent);
        self.refresh();
        self.composer.focused = !self.hides_chat();
        self.load_open_channel();
    }

    fn load_open_channel(&mut self) {
        let Some(channel) = self.channel else {
            return;
        };
        if !self.online() || self.is_locked() || self.waiting_for_latest_dm() {
            return;
        }
        self.history_error = None;
        self.session.find_call(channel);
        if let Place::Guild(guild) = self.place {
            self.session.subscribe_members(guild, channel);
        }
        let cache = self.session.cache();
        let Some(info) = cache.channel(channel) else {
            return;
        };
        let forum = info.kind.has_posts();
        drop(cache);
        if forum {
            self.session.load_forum(channel);
        } else if !self.hides_chat() {
            self.session.open_history(channel);
        }
    }

    pub fn jump_to(&mut self, message: MessageId) {
        self.show_chat();
        self.uncover_voice_chat();
        if let Some(channel) = self.channel {
            self.reading.remove(&channel);
        }
        self.jump = Some(Jump::Message {
            id: message,
            requested: false,
        });
    }

    fn is_folded(&self, channel: ChannelId, message: MessageId) -> bool {
        let cache = self.session.cache();
        cache
            .messages(channel)
            .and_then(|messages| messages.get(message))
            .is_some_and(|entry| cache.is_blocked(entry.message.author.id))
    }

    fn follow_jump(&mut self, tx: &mut Tx) -> bool {
        let Some(jump) = self.jump else {
            return false;
        };
        let Some(view) = self.snapshot.channel.as_ref() else {
            self.jump = None;
            return false;
        };
        if !view.history_loaded && (self.online() || view.messages.is_empty()) {
            return false;
        }
        match jump {
            Jump::Newest => {
                tx.scroll_to_bottom(view.list_key());
                self.jump = None;
                false
            }
            Jump::Unread => {
                self.jump = None;
                if let Some(key) = view.unread_target() {
                    tx.scroll_center(key.to_owned());
                }
                false
            }
            Jump::Message { id, requested } => {
                if let Some(message) = view
                    .messages
                    .iter()
                    .find(|message| message.id == id && message.blocked == 0)
                {
                    tx.scroll_center(message.key.clone());
                    self.highlight = Some(id);
                    self.jump = None;
                    return true;
                }
                let Some(channel) = self.channel else {
                    self.jump = None;
                    return false;
                };
                if !self.show_blocked && self.is_folded(channel, id) {
                    self.show_blocked = true;
                    self.refresh();
                    return true;
                }
                if !self.online() {
                    self.jump = None;
                    self.notice = Some("That message isn't available offline.".to_owned());
                    return true;
                }
                if self.session.history_loading(channel) {
                    return false;
                }
                if !requested {
                    self.session.load_around(channel, id);
                    self.jump = Some(Jump::Message {
                        id,
                        requested: true,
                    });
                    return false;
                }
                let current = self.seen_version == Some(self.session.cache().version());
                if current {
                    self.jump = None;
                    self.notice = Some("That message couldn't be found.".to_owned());
                    return true;
                }
                false
            }
        }
    }

    fn open_emoji(&mut self, purpose: Purpose, habits: crate::emoji::Habits) {
        let cache = self.session.cache();
        let guild = match purpose {
            Purpose::Profile => None,
            Purpose::Compose | Purpose::Edit | Purpose::Answer(_) | Purpose::React(_) => {
                self.guild_here(&cache)
            }
        };
        let panel = crate::emoji::Panel::new(purpose, habits, guild, &cache);
        drop(cache);
        self.composer.focused = false;
        self.emoji = Some(panel);
    }

    fn update_completion(&mut self) {
        let range = self.composer.range();
        if self
            .completion_key
            .as_ref()
            .is_some_and(|(text, selection)| *selection == range && *text == self.composer.text)
        {
            return;
        }
        self.completion_key = Some((self.composer.text.clone(), range));
        let commanding = completion::command_query(&self.composer).is_some();
        if commanding && matches!(self.draft, Draft::Edit { .. }) {
            self.completion = None;
            return;
        }
        if commanding
            && self.online()
            && let Some(channel) = self.channel
        {
            self.session.load_commands(channel);
        }
        let cache = self.session.cache();
        let next = self
            .channel
            .and_then(|channel| cache.channel(channel))
            .and_then(|channel| completion::complete(&cache, channel, &self.composer));
        drop(cache);

        if next.as_ref().map(|next| next.start) != self.completion_dismissed {
            self.completion_dismissed = None;
        }
        self.completion = next.filter(|next| Some(next.start) != self.completion_dismissed);
    }

    pub fn accept_completion(&mut self, index: Option<usize>) {
        let Some(completion) = self.completion.take() else {
            return;
        };
        let Some(item) = completion.items.get(index.unwrap_or(completion.index)) else {
            return;
        };
        if item.kind == completion::ItemKind::Command {
            let key = item.tag.clone();
            self.open_command(&key);
            return;
        }
        if item.kind == completion::ItemKind::Glyph {
            self.composer
                .set_selection(completion.start, completion.end);
            self.composer.insert(&item.tag);
        } else {
            self.composer.replace_with_pill(
                completion.start..completion.end,
                item.tag.clone(),
                &item.label,
            );
        }
        self.composer.insert(" ");
        self.composer.focused = true;
    }

    fn guild_here(&self, cache: &Cache) -> Option<GuildId> {
        cache.channel(self.channel?)?.guild_id
    }

    fn finish_emoji_name(&mut self) {
        if self.composer.text.len() != self.last_draft.len() + 1 {
            return;
        }
        let cache = self.session.cache();
        let here = self.guild_here(&cache);
        crate::shortcodes::finish_typed(&mut self.composer, |name| {
            crate::shortcodes::find(&cache, here, name)
        });
        drop(cache);
    }

    fn notice_draft(&mut self, silent: bool) {
        self.finish_emoji_name();
        self.update_completion();
        if self.composer.text == self.last_draft {
            return;
        }
        self.keep_landing();
        self.last_draft.clone_from(&self.composer.text);
        let Some(channel) = self.channel else {
            return;
        };
        if self.connection != ConnectionState::Connected
            || silent
            || self.composer.text.trim().is_empty()
        {
            return;
        }
        self.session.start_typing(channel);
    }
}

fn game_list_source(backend: &Backend, transport: Transport) -> Option<games::ListSource> {
    Some(games::ListSource {
        transport,
        url: backend.replay.as_ref().map_or_else(
            || discidium_core::GAME_LIST_URL.to_owned(),
            |replay| format!("{}/detectables/games-v1.json", replay.api_url()),
        ),
        file: backend.data_dir.as_ref().map(|dir| dir.join("games.json")),
    })
}

pub fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

pub mod accounts;
pub mod broadcast;
pub mod calls;
pub mod channels;
mod chat_images;
mod code_login;
pub mod completion;
mod conversations;
mod downloads;
pub mod emoji;
mod emoji_uses;
pub mod field_menu;
pub mod files;
mod forms;
pub mod group_edit;
pub mod groups;
pub mod guilds;
mod history;
mod last_place;
pub mod lightbox;
pub mod listening;
pub mod message_text;
mod messages;
mod navigation;
pub mod notes;
mod offline;
mod password_login;
pub mod pictures;
mod plugins;
pub mod polls;
mod popover;
pub mod posts;
mod preferences;
pub mod prefetch;
pub mod profile;
pub mod profile_edit;
mod reading;
pub mod recording;
mod rejoin;
pub mod search;
pub mod servers;
pub mod shortcuts;
pub mod stage;
mod stores;
mod talk;
#[cfg(test)]
mod tests;
pub mod threads;
mod unsent;
mod updating;
pub mod user_card;
pub mod video;
mod voice;
pub mod votes;
mod windows;
