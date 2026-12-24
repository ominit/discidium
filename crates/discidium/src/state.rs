use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use discidium_core::http::WebApp;
use discidium_core::model::gateway::Event;
use discidium_core::model::{ChannelId, GuildId, MessageId};
use discidium_core::net::Transport;
use discidium_core::{
    Account, AccountKind, Cache, ClientEvent, ClientProperties, ConnectionState, Fingerprint,
    Liveness, Session, SessionConfig, SessionId,
};
use discidium_dnd_idle::DndIdle;
use discidium_replay::{FakeDiscord, Recorder};
use discidium_update::Updates;
use jiff::ZonedDateTime;
use rune::{TextEdit, Tx};
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tracing::warn;

use crate::activity::Activity;
use crate::games::{self, Games};
use crate::images::{AVATAR_PT, Images};
use crate::links::{self, Links};
use crate::markdown::Rendered;
use crate::settings::{Settings, Store};
use crate::snapshot::{self, Place, Snapshot};
use crate::switcher::{Scope, Switcher, Target};
use crate::{cookies, keychain, notify, web_app};

pub use code_login::{CodeLogin, CodeStage, CodeUpdate};
pub use password_login::{CaptchaPage, PasswordUpdate, SecondStep, SignIn};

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
    StoredAccounts(Option<Vec<Account>>),
    Properties(Box<ClientProperties>),
    OpenChannel(ChannelId),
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
    Avatar {
        url: String,
        bytes: Vec<u8>,
    },
    GameList(Vec<discidium_core::Game>),
    RunningGame(Option<discidium_core::Game>),
    LinkRules(Vec<links::Provider>),
    Audio(discidium_audio::AudioEvent),
    AudioDevices(discidium_audio::Devices),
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
    pub adding: bool,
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
            adding: false,
            code: None,
            attempt: None,
            fingerprint: Fingerprint::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Draft {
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
    Leave(GuildId),
    Block(discidium_core::model::UserId),
    Unfriend(discidium_core::model::UserId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsPage {
    Account,
    Appearance,
    Messages,
    Activity,
    Voice,
    Notifications,
    Plugins,
}

pub struct ClientScreen {
    pub session: Session,
    pub connection: ConnectionState,
    pub place: Place,
    pub channel: Option<ChannelId>,
    pub composer: TextEdit,
    pub snapshot: Snapshot,
    pub settings: Option<SettingsPage>,
    pub spot: Spot,
    pub confirm: Option<Confirm>,
    pub files: Vec<files::StagedFile>,
    pub uploading: usize,
    pub history_error: Option<(ChannelId, String)>,
    pub at_bottom: bool,
    last_channels: std::collections::BTreeMap<GuildId, ChannelId>,
    pub draft: Draft,
    pub menu: Option<MessageId>,
    pub status_menu: bool,
    pub status_field: TextEdit,
    pub switcher: Option<Switcher>,
    pub revealed: std::collections::BTreeSet<MessageId>,
    pub open_folders: std::collections::BTreeSet<i64>,
    pub rail_seen: std::collections::BTreeSet<String>,
    drafts: std::collections::BTreeMap<ChannelId, TextEdit>,
    pub join: Option<JoinDialog>,
    hold_ack: Option<ChannelId>,
    pub lightbox: Option<Lightbox>,
    pub search_field: TextEdit,
    pub search: Option<search::Search>,
    pub pins_open: bool,
    pub highlight: Option<MessageId>,
    jump: Option<Jump>,
    pub context: Option<ContextTarget>,
    pub profile: Option<discidium_core::model::UserId>,
    pub emoji: Option<crate::emoji::Panel>,
    pub form: Option<crate::form::Form>,
    pub forwarding: Option<(ChannelId, MessageId)>,
    pub show_blocked: bool,
    pub friends_tab: crate::snapshot::FriendsTab,
    pub friend_field: TextEdit,
    pub friend_search: TextEdit,
    pub group: Option<GroupDialog>,
    shown_minute: u64,
    pub revealed_account: bool,
    pub open_plugin: Option<&'static str>,
    seen_reactions: std::collections::BTreeSet<MessageId>,
    pub completion: Option<completion::Completion>,
    completion_key: Option<(String, (usize, usize))>,
    completion_dismissed: Option<usize>,
    unread_from: Option<MessageId>,
    pub notice: Option<String>,
    seen_version: Option<u64>,
    last_draft: String,
    save_on_connect: bool,
    connected_once: bool,
    token: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextTarget {
    Guild(GuildId),
    Channel(ChannelId),
    Friend(discidium_core::model::UserId),
}

pub struct GroupDialog {
    pub query: TextEdit,
    pub chosen: Vec<discidium_core::model::UserId>,
}

const UNREAD_JUMP_AFTER: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Jump {
    Message { id: MessageId, requested: bool },
    Unread,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lightbox {
    pub image: crate::snapshot::Preview,
    pub original: String,
    pub name: String,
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

pub struct Backend {
    pub runtime: Handle,
    pub wake: Wake,
    pub keychain: bool,
    pub notifications: bool,
    pub activity: Activity,
    pub audio: bool,
    pub fetch_images: bool,
    pub settings: Store,
    pub data_dir: Option<PathBuf>,
    pub replay: Option<FakeDiscord>,
    pub recorder: Option<Arc<Recorder>>,
    pub updates: Option<Updates>,
    pub web_app: Option<WebApp>,
}

struct PendingSession {
    account: Account,
    save_on_connect: bool,
    activate: bool,
}

pub struct State {
    backend: Backend,
    inbox_tx: Sender<Inbox>,
    inbox: Receiver<Inbox>,
    pub screen: Screen,
    pub settings: Settings,
    pub dnd_idle: Arc<DndIdle>,
    links: Links,
    staged_files: u64,
    pub images: Images,
    pub games: Games,
    started: Instant,
    title: String,
    scratch: TextEdit,
    parked: Vec<ClientScreen>,
    keychain_writable: bool,
    properties: ClientProperties,
    transport: Option<Transport>,
    liveness: Arc<Liveness>,
    last_input: Option<Instant>,
    conversations: conversations::Saved,
    awaiting_properties: Option<Vec<PendingSession>>,
    pub voice: voice::Desk,
    pub updating: updating::Updating,
    goodbye: Option<mpsc::Sender<Infallible>>,
    goodbyes: mpsc::Receiver<Infallible>,
}

impl State {
    pub fn new(mut backend: Backend) -> Self {
        let (inbox_tx, inbox) = channel();
        let properties = ClientProperties::detect();
        let transport = Transport::browser(
            &Arc::new(cookies::open(
                backend
                    .data_dir
                    .as_ref()
                    .map(|dir| dir.join("cookies.json")),
            )),
            &properties.accept_language(),
        )
        .inspect_err(|error| warn!(%error, "could not set up networking"))
        .ok();
        let images = Images::new(
            backend.runtime.clone(),
            inbox_tx.clone(),
            Arc::clone(&backend.wake),
            transport.clone().filter(|_| backend.fetch_images),
        );
        let settings = backend.settings.load();
        let updating = updating::Updating::new(backend.updates.take());
        let conversations = conversations::Saved::load(
            backend
                .data_dir
                .as_ref()
                .map(|dir| dir.join("bot-conversations.json")),
        );
        let (goodbye, goodbyes) = mpsc::channel(1);
        let mut state = Self {
            backend,
            inbox_tx,
            inbox,
            screen: Screen::Starting,
            dnd_idle: Arc::new(DndIdle::new(settings.dnd_idle())),
            settings,
            links: Links::default(),
            staged_files: 0,
            images,
            games: Games::default(),
            started: Instant::now(),
            title: String::new(),
            scratch: TextEdit::new(""),
            parked: Vec::new(),
            keychain_writable: true,
            properties,
            transport: transport.clone(),
            liveness: Arc::default(),
            last_input: None,
            awaiting_properties: None,
            voice: voice::Desk::default(),
            updating,
            goodbye: Some(goodbye),
            goodbyes,
            conversations,
        };
        if let Some(app) = state.backend.web_app.clone()
            && let Some(transport) = transport
        {
            state.awaiting_properties = Some(Vec::new());
            web_app::visit(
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
                state.inbox_tx.clone(),
                Arc::clone(&state.backend.wake),
            );
        }
        if state.settings.clean_links {
            state.load_link_rules();
        }
        if state.backend.notifications {
            notify::on_click(state.inbox_tx.clone(), Arc::clone(&state.backend.wake));
        }
        if state.backend.replay.is_some() {
            state.start_session(
                Account {
                    kind: AccountKind::User,
                    token: "replay".to_owned(),
                },
                false,
                true,
            );
        } else if state.backend.keychain {
            keychain::load(state.inbox_tx.clone(), Arc::clone(&state.backend.wake));
        } else {
            state.show_login(None);
        }
        state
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
        self.liveness.set_focused(focused, unix_ms());
        self.updating.focus(focused);
    }

    pub fn poll(&mut self, tx: &mut Tx) -> bool {
        let mut changed = false;
        while let Ok(message) = self.inbox.try_recv() {
            changed = true;
            self.receive(message);
        }
        changed |= self.previews_ready();
        self.open_captcha(tx);
        self.close_audio_when_due(tx);
        changed |= self.updating.poll(tx);
        let input = rune::last_input();
        if input != self.last_input {
            self.last_input = input;
            self.liveness.touch(unix_ms());
        }
        if let Screen::Client(client) = &self.screen
            && client.connection == ConnectionState::Connected
            && self.settings.share_games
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
                &self.backend.runtime,
                &self.inbox_tx,
                &self.backend.wake,
                Instant::now(),
            );
            tx.wake_after(games::SCAN_EVERY);
        }
        let dnd_idle = Arc::clone(&self.dnd_idle);
        let started = self.started;
        let activity = self.backend.activity.clone();
        let silent = self.settings.silent_typing;
        let who_reacted = self.settings.who_reacted;
        let Some(client) = self.client_mut() else {
            return changed;
        };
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
        if let Some(channel) = client.channel
            && client.hold_ack != Some(channel)
            && !client.is_locked()
            && client.is_watching(channel)
        {
            client.session.ack(channel);
        }
        let mut wanted_presence = None;
        if client.connection == ConnectionState::Connected {
            let now = Instant::now();
            let last_input = activity.last_activity(rune::last_input(), started, now);
            wanted_presence = dnd_idle.tick(now, last_input, unix_ms());
        }
        if dnd_idle.settings().enabled {
            tx.wake_after(Duration::from_secs(15));
        }
        let stale = client.seen_version != Some(client.session.cache().version());
        let typing = client
            .snapshot
            .channel
            .as_ref()
            .is_some_and(|channel| channel.typing.is_some())
            || client.snapshot.channels.iter().any(|item| item.typing);
        if stale || typing {
            client.refresh();
            client.load_reactors(who_reacted);
            changed = true;
        }
        if client
            .snapshot
            .channel
            .as_ref()
            .is_some_and(|channel| channel.typing.is_some())
            || client.snapshot.channels.iter().any(|item| item.typing)
        {
            tx.wake_after(Duration::from_secs(1));
        }
        changed |= client.follow_jump(tx);
        if client.channel.is_none()
            && client
                .snapshot
                .friends
                .iter()
                .any(|item| item.playing.is_some())
        {
            tx.wake_after(Duration::from_mins(1));
            let minute = unix_ms() / 60_000;
            changed |= client.shown_minute != minute;
            client.shown_minute = minute;
        }
        if client.pins_open
            && let Some(channel) = client.channel
            && client.session.cache().pins(channel).is_none()
        {
            client.session.load_pins(channel);
        }
        if let Some(wanted) = wanted_presence {
            let sessions = self
                .client()
                .into_iter()
                .chain(self.parked.iter())
                .filter(|client| client.connection == ConnectionState::Connected);
            for client in sessions {
                if let Err(error) = client.session.update_presence(|presence| {
                    presence.status = wanted.status;
                    presence.afk = wanted.afk;
                    presence.since = wanted.since;
                }) {
                    warn!(%error, "could not update the presence");
                }
            }
        }
        if changed {
            self.request_images();
            self.update_title(tx);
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

    fn request_images(&mut self) {
        let Some(client) = self.client() else {
            return;
        };
        let snapshot = &client.snapshot;
        let pinned = snapshot
            .pins
            .iter()
            .flatten()
            .flatten()
            .map(|pin| &pin.content);
        let found = client
            .search
            .iter()
            .flat_map(|search| search.results.hits())
            .map(|hit| &hit.content);
        let bio = snapshot
            .profile
            .iter()
            .filter_map(|profile| profile.bio.as_ref());
        let wanted: Vec<(String, f32)> = snapshot
            .me
            .iter()
            .filter_map(|me| me.avatar.clone())
            .chain(
                client
                    .completion
                    .iter()
                    .flat_map(|completion| &completion.items)
                    .filter_map(|item| item.avatar.clone()),
            )
            .chain(
                snapshot
                    .friends
                    .iter()
                    .filter_map(|item| item.playing.as_ref()?.image.clone()),
            )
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
            .chain(client.composer.pills().filter_map(|(_, tag)| {
                let inner = tag.strip_prefix('<')?.strip_suffix('>')?;
                crate::markdown::Emoji::parse(inner).map(|emoji| emoji.url())
            }))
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
            .chain(
                client
                    .switcher
                    .iter()
                    .flat_map(|switcher| &switcher.hits)
                    .filter_map(|hit| hit.avatar.clone()),
            )
            .map(|url| (url, AVATAR_PT))
            .chain(
                snapshot
                    .channel
                    .iter()
                    .flat_map(|channel| &channel.messages)
                    .flat_map(|message| message.images(self.settings.who_reacted))
                    .map(|(url, size)| (url.into_owned(), size)),
            )
            .chain(pinned.chain(found).chain(bio).flat_map(Rendered::images))
            .chain(
                client
                    .lightbox
                    .iter()
                    .map(|lightbox| (lightbox.image.url.clone(), lightbox.image.longest())),
            )
            .collect();
        for (url, size_pt) in wanted {
            self.images.request(&url, size_pt);
        }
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
                for (index, account) in accounts.into_iter().enumerate() {
                    self.start_session(account, false, index == 0);
                }
            }
            Inbox::Properties(properties) => {
                self.properties = *properties;
                for pending in self.awaiting_properties.take().unwrap_or_default() {
                    self.start_session(pending.account, pending.save_on_connect, pending.activate);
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
            Inbox::OpenChannel(channel) => self.reveal_channel(channel),
            Inbox::Avatar { url, bytes } => self.images.loaded(url, bytes),
            Inbox::GameList(games) => self.games.list_loaded(games),
            Inbox::RunningGame(game) => {
                if self.games.observe(game, unix_ms()) {
                    self.report_game();
                }
            }
            Inbox::LinkRules(rules) => self.links.loaded(rules),
            Inbox::Audio(event) => self.audio_event(event),
            Inbox::AudioDevices(devices) => self.voice.devices = devices,
        }
    }

    fn client_event(&mut self, session: SessionId, event: ClientEvent) {
        let keychain = self.backend.keychain;
        let notifications = self.backend.notifications
            && self.settings.desktop_notifications
            && !self.dnd_idle.suppresses_notifications();
        self.remember_conversations(session, &event);
        self.call_event(session, &event);
        let dnd_idle = Arc::clone(&self.dnd_idle);
        if let ClientEvent::Gateway(gateway) = &event
            && matches!(gateway.as_ref(), Event::UserSettingsProtoUpdate(_))
        {
            self.report_presence();
        }
        if self
            .client()
            .is_none_or(|client| client.session.id() != session)
        {
            self.background_event(session, &event, notifications);
            return;
        }
        let Some(client) = self.client_mut() else {
            return;
        };
        if let ClientEvent::Gateway(gateway) = &event
            && let Event::MessageCreate(message) = gateway.as_ref()
            && notifications
            && !client.is_watching(message.channel_id)
            && let Some(alert) = notify::alert_for(&client.session.cache(), message)
        {
            notify::post(alert);
        }
        if let ClientEvent::ChannelOpened { channel } = &event {
            let channel = *channel;
            self.reveal_channel(channel);
            return;
        }
        if let ClientEvent::RequestFailed { action, error } = &event {
            client.notice = Some(format!("Couldn't {action}: {error}"));
        }
        if let ClientEvent::HistoryFailed { channel, error } = &event {
            client.history_error = Some((*channel, error.clone()));
        }
        if matches!(event, ClientEvent::UploadFinished { .. }) {
            client.uploading = client.uploading.saturating_sub(1);
        }
        if let ClientEvent::Gateway(gateway) = &event
            && matches!(gateway.as_ref(), Event::RequiredAction(_))
            && !client.is_locked()
        {
            client.load_open_channel();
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
        if let ClientEvent::FormOpened(form) = &event {
            client.open_modal(Arc::clone(form));
        }
        if matches!(event, ClientEvent::CommandsLoaded { .. }) {
            client.completion_key = None;
        }

        let ClientEvent::Connection(connection) = event else {
            return;
        };
        let mut remember = false;
        match &connection {
            ConnectionState::Connected => {
                client.connected_once = true;
                client.load_open_channel();
                dnd_idle.reset_sent();
                if client.save_on_connect && keychain {
                    client.save_on_connect = false;
                    remember = true;
                }
            }
            ConnectionState::Failed { reason } if !client.connected_once => {
                let reason = reason.clone();
                self.show_login(Some(reason));
                self.save_accounts();
                return;
            }

            ConnectionState::Failed { .. }
            | ConnectionState::Connecting
            | ConnectionState::Reconnecting { .. } => {}
        }
        let connected = connection == ConnectionState::Connected;
        client.connection = connection;
        if remember {
            self.save_accounts();
        }
        if connected {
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
        if let Some(index) = self
            .parked
            .iter()
            .position(|client| client.session_token() == token)
        {
            let existing = self.parked.remove(index);
            self.screen = Screen::Client(Box::new(existing));
            return;
        }
        self.start_session(Account { kind, token }, true, true);
    }

    pub fn toggle_bot(&mut self) {
        if let Some(form) = self.login_form_mut() {
            form.bot = !form.bot;
        }
    }

    fn start_session(&mut self, account: Account, save_on_connect: bool, activate: bool) {
        if let Some(waiting) = &mut self.awaiting_properties {
            waiting.push(PendingSession {
                account,
                save_on_connect,
                activate,
            });
            if activate {
                self.screen = Screen::Starting;
            }
            return;
        }
        let token = account.token.clone();
        let kind = account.kind;
        let mut config = SessionConfig::new(account);
        config.properties = self.properties.clone();
        if kind == AccountKind::User {
            config.transport.clone_from(&self.transport);
        }
        config.liveness = Arc::clone(&self.liveness);
        config.goodbye.clone_from(&self.goodbye);
        config.middleware.push(Arc::clone(&self.dnd_idle) as _);
        if let Some(recorder) = &self.backend.recorder {
            config.tap = Some(Arc::clone(recorder) as _);
        }
        if let Some(replay) = &self.backend.replay {
            config.endpoints.api = replay.api_url();
            config.endpoints.gateway = replay.gateway_url();
            config.compress = false;
        }
        let started = {
            let _entered = self.backend.runtime.enter();
            Session::start(config)
        };
        let session = match started {
            Ok(session) => session,
            Err(error) => {
                if !activate {
                    warn!(%error, "could not start a saved account");
                    return;
                }
                self.show_login(Some(error.to_string()));
                return;
            }
        };
        let mut events = session.subscribe();
        let inbox = self.inbox_tx.clone();
        let wake = Arc::clone(&self.backend.wake);
        let id = session.id();
        self.backend.runtime.spawn(async move {
            while let Some(event) = events.recv().await {
                if inbox.send(Inbox::Client { session: id, event }).is_err() {
                    return;
                }
                wake();
            }
        });
        let client = ClientScreen {
            session,
            connection: ConnectionState::Connecting,
            place: Place::Home,
            channel: None,
            composer: TextEdit::new(""),
            snapshot: Snapshot::default(),
            settings: None,
            spot: Spot::default(),
            confirm: None,
            files: Vec::new(),
            uploading: 0,
            history_error: None,
            at_bottom: true,
            last_channels: std::collections::BTreeMap::new(),
            draft: Draft::Message,
            menu: None,
            status_menu: false,
            status_field: TextEdit::new(""),

            switcher: None,
            revealed: std::collections::BTreeSet::new(),
            open_folders: std::collections::BTreeSet::new(),
            rail_seen: std::collections::BTreeSet::new(),
            drafts: std::collections::BTreeMap::new(),

            join: None,
            hold_ack: None,
            lightbox: None,
            search_field: TextEdit::new(""),
            search: None,
            pins_open: false,
            highlight: None,
            jump: None,
            context: None,
            profile: None,
            emoji: None,
            form: None,
            forwarding: None,
            show_blocked: false,

            friends_tab: crate::snapshot::FriendsTab::default(),
            friend_field: TextEdit::new(""),
            friend_search: TextEdit::new(""),
            group: None,
            shown_minute: 0,
            revealed_account: false,
            open_plugin: None,
            seen_reactions: std::collections::BTreeSet::new(),

            completion: None,
            completion_key: None,
            completion_dismissed: None,

            unread_from: None,

            notice: None,
            seen_version: None,
            last_draft: String::new(),
            save_on_connect,
            connected_once: false,
            token,
        };
        if !activate {
            self.parked.push(client);
            return;
        }
        if let Screen::Client(previous) = std::mem::replace(&mut self.screen, Screen::Starting) {
            self.parked.push(*previous);
        }
        self.screen = Screen::Client(Box::new(client));
    }

    fn save_accounts(&self) {
        if self.backend.keychain && self.keychain_writable {
            keychain::save(self.accounts());
        }
    }

    fn accounts(&self) -> Vec<(AccountKind, String)> {
        self.client()
            .into_iter()
            .chain(self.parked.iter())
            .map(|client| (client.session.kind(), client.session_token()))
            .collect()
    }

    fn background_event(&mut self, session: SessionId, event: &ClientEvent, notifications: bool) {
        let keychain = self.backend.keychain;
        let Some(client) = self
            .parked
            .iter_mut()
            .find(|client| client.session.id() == session)
        else {
            return;
        };
        if let ClientEvent::Gateway(gateway) = event
            && let Event::MessageCreate(message) = gateway.as_ref()
            && notifications
            && let Some(alert) = notify::alert_for(&client.session.cache(), message)
        {
            notify::post(alert);
        }
        if let ClientEvent::Connection(ConnectionState::Failed { .. }) = event
            && !client.connected_once
        {
            self.parked.retain(|client| client.session.id() != session);
            self.save_accounts();
            return;
        }
        if let ClientEvent::Connection(connection) = event {
            client.connection = connection.clone();
            if *connection == ConnectionState::Connected {
                client.connected_once = true;
                client.load_open_channel();
                if client.save_on_connect && keychain {
                    client.save_on_connect = false;
                    self.save_accounts();
                }
                self.report_presence();
            }
        }
    }

    pub fn add_account(&mut self) {
        if let Screen::Client(mut current) = std::mem::replace(&mut self.screen, Screen::Starting) {
            current.status_menu = false;
            self.parked.push(*current);
        }
        self.show_login(None);
    }

    pub fn cancel_add_account(&mut self) {
        if let Some(previous) = self.parked.pop() {
            self.screen = Screen::Client(Box::new(previous));
        }
    }

    pub fn switch_account(&mut self, index: usize) {
        if index >= self.parked.len() {
            return;
        }
        let next = self.parked.remove(index);
        if let Screen::Client(current) =
            std::mem::replace(&mut self.screen, Screen::Client(Box::new(next)))
        {
            self.parked.insert(index, *current);
        }
        if let Some(client) = self.client_mut() {
            client.status_menu = false;
            client.refresh();
        }
        self.report_presence();
    }

    pub fn other_accounts(&self) -> impl Iterator<Item = &ClientScreen> {
        self.parked.iter()
    }

    pub fn quit(&mut self) {
        self.updating.quitting();
        if let Some((client, _)) = self.call() {
            client.session.leave_call();
        }
        self.goodbye = None;
        self.parked.clear();
        self.screen = Screen::Starting;
        let goodbyes = self.goodbyes.recv();
        let said = self
            .backend
            .runtime
            .block_on(async { tokio::time::timeout(GOODBYE_WITHIN, goodbyes).await });
        if said.is_err() {
            warn!("quit before Discord was told");
        }
        self.updating.finish_quitting();
    }

    pub fn logout(&mut self) {
        if self.call_here().is_some() {
            self.leave_voice();
        }
        match self.parked.pop() {
            Some(mut next) => {
                next.status_menu = false;
                next.refresh();
                self.screen = Screen::Client(Box::new(next));
            }
            None => self.show_login(None),
        }
        self.save_accounts();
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

    fn is_watching(&self, channel: ChannelId) -> bool {
        self.channel == Some(channel)
            && rune::last_input().is_some_and(|at| at.elapsed() < WATCHING)
    }

    fn session_token(&self) -> String {
        self.token.clone()
    }

    pub fn refresh(&mut self) {
        if let Place::Guild(guild) = self.place
            && self.session.cache().guild(guild).is_none()
        {
            self.place = Place::Home;
            self.channel = None;
        }
        let cache = self.session.cache();
        let version = cache.version();
        let snapshot = snapshot::build(
            &cache,
            &snapshot::Focus {
                unread_from: self.unread_from,
                profile: self.profile,
                pins: self.pins_open,
                show_blocked: self.show_blocked,
                ..snapshot::Focus::at(self.place, self.channel)
            },
            Instant::now(),
            &ZonedDateTime::now(),
        );
        drop(cache);
        self.seen_version = Some(version);
        self.snapshot = snapshot;
    }

    pub(super) fn leave_channel(&mut self) {
        let Some(previous) = self.channel.take() else {
            return;
        };
        let editing = matches!(self.draft, Draft::Edit { .. });
        if !editing && !self.composer.text.trim().is_empty() {
            self.drafts.insert(previous, self.composer.clone());
        } else {
            self.drafts.remove(&previous);
        }
        self.composer = TextEdit::new("");
        self.files.clear();
        self.draft = Draft::Message;
    }

    fn open(&mut self, channel: ChannelId) {
        if self.channel == Some(channel) {
            self.settings = None;
            self.composer.focused = true;
            self.load_open_channel();
            return;
        }
        self.leave_channel();
        self.show_blocked = false;
        self.seen_reactions.clear();
        self.emoji = None;
        self.settings = None;
        self.draft = Draft::Message;
        self.menu = None;
        self.confirm = None;
        self.search = None;
        self.profile = None;
        self.history_error = None;
        self.at_bottom = true;
        self.channel = Some(channel);
        if let Place::Guild(guild) = self.place {
            self.last_channels.insert(guild, channel);
        }
        self.unread_from = self.session.cache().unread_since(channel);
        self.highlight = None;
        self.pins_open = false;
        self.hold_ack = None;

        self.jump = self.unread_from.map(|_| Jump::Unread);
        self.composer = self.drafts.remove(&channel).unwrap_or_default();
        let end = self.composer.text.len();
        self.composer.set_caret(end);
        self.composer.focused = true;
        self.last_draft.clone_from(&self.composer.text);
        self.refresh();
        self.session.ack(channel);
        self.load_open_channel();
    }

    fn load_open_channel(&mut self) {
        let Some(channel) = self.channel else {
            return;
        };
        if self.is_locked() {
            return;
        }
        self.history_error = None;
        if let Place::Guild(guild) = self.place {
            self.session.subscribe_members(guild, channel);
        }
        let cache = self.session.cache();
        let Some(info) = cache.channel(channel) else {
            return;
        };
        let forum = info.kind.has_posts();
        let loaded = cache
            .messages(channel)
            .is_some_and(|messages| messages.history_loaded);
        drop(cache);
        if forum {
            self.session.load_forum(channel);
        } else if !loaded {
            self.session.load_history(channel);
        }
    }

    pub fn jump_to(&mut self, message: MessageId) {
        self.jump = Some(Jump::Message {
            id: message,
            requested: false,
        });
    }

    fn load_reactors(&self, wanted: bool) {
        let Some(channel) = self.channel.filter(|_| wanted) else {
            return;
        };
        for message in &self.seen_reactions {
            self.session.load_reactors(channel, *message);
        }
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
        if !view.history_loaded {
            return false;
        }
        match jump {
            Jump::Unread => {
                self.jump = None;
                let Some(index) = view.messages.iter().position(|message| message.new_divider)
                else {
                    return false;
                };
                if view.messages.len() - index > UNREAD_JUMP_AFTER
                    && let Some(message) = view.messages.get(index)
                {
                    tx.scroll_center(message.key.clone());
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

    fn open_emoji(&mut self, purpose: crate::emoji::Purpose, tab: crate::emoji::Tab) {
        let cache = self.session.cache();
        let guild = self.guild_here(&cache);
        let panel = crate::emoji::Panel::new(purpose, tab, guild, &cache);
        drop(cache);
        self.composer.focused = false;
        self.emoji = Some(panel);
    }

    fn update_completion(&mut self) {
        let key = (self.composer.text.clone(), self.composer.range());
        if self.completion_key.as_ref() == Some(&key) {
            return;
        }
        self.completion_key = Some(key);
        let commanding = completion::command_query(&self.composer).is_some();
        if commanding && matches!(self.draft, Draft::Edit { .. }) {
            self.completion = None;
            return;
        }
        if commanding && let Some(channel) = self.channel {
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
        self.last_draft.clone_from(&self.composer.text);
        let Some(channel) = self.channel else {
            return;
        };
        if silent || self.composer.text.trim().is_empty() {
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

mod code_login;
pub mod completion;
mod conversations;
mod emoji;
pub mod files;
mod forms;
pub mod groups;
mod messages;
mod navigation;
mod password_login;
mod preferences;
pub mod search;
mod status;
#[cfg(test)]
mod tests;
mod updating;
mod voice;
