use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use discidium_core::model::gateway::Event;
use discidium_core::model::{ChannelId, GuildId, MessageId};
use discidium_core::net::Transport;
use discidium_core::{
    Account, AccountKind, ClientEvent, ClientProperties, ConnectionState, Session, SessionConfig,
    SessionId,
};
use discidium_dnd_idle::{DndIdle, Settings as DndIdleSettings};
use discidium_replay::{FakeDiscord, Recorder};
use discidium_silent_typing::SilentTyping;
use jiff::ZonedDateTime;
use rune::{TextEdit, Tx};
use tokio::runtime::Handle;
use tracing::warn;

use crate::activity::Activity;
use crate::games::{self, Games};
use crate::images::{AVATAR_PT, Images};
use crate::settings::{Settings, Store};
use crate::snapshot::{self, Place, Snapshot};
use crate::switcher::Switcher;
use crate::{cookies, keychain, notify, web_build};

const TYPING_REPEAT: Duration = Duration::from_secs(8);
const WATCHING: Duration = Duration::from_mins(2);
const IDLE_CHOICES: [u64; 5] = [1, 5, 10, 15, 30];

pub type Wake = Arc<dyn Fn() + Send + Sync>;

pub enum Inbox {
    Client {
        session: SessionId,
        event: ClientEvent,
    },
    StoredAccounts(Option<Vec<Account>>),
    WebBuild(Option<u64>),
    OpenChannel(ChannelId),
    Avatar {
        url: String,
        bytes: Vec<u8>,
    },
    Detectable(Vec<discidium_game_activity::Game>),
    Processes(std::collections::BTreeSet<String>),
}

pub struct LoginForm {
    pub token: TextEdit,
    pub bot: bool,
    pub error: Option<String>,
    pub adding: bool,
}

impl LoginForm {
    fn new(error: Option<String>) -> Self {
        let mut token = TextEdit::new("").secure();
        token.focused = true;
        Self {
            token,
            bot: false,
            error,
            adding: false,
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

pub struct ClientScreen {
    pub session: Session,
    pub connection: ConnectionState,
    pub place: Place,
    pub channel: Option<ChannelId>,
    pub composer: TextEdit,
    pub snapshot: Snapshot,
    pub settings_open: bool,
    pub draft: Draft,
    pub menu: Option<MessageId>,
    pub status_menu: bool,
    pub status_field: TextEdit,
    pub switcher: Option<Switcher>,
    pub revealed: std::collections::BTreeSet<MessageId>,
    pub open_folders: std::collections::BTreeSet<i64>,
    drafts: std::collections::BTreeMap<ChannelId, TextEdit>,
    pub join: Option<JoinDialog>,
    pub confirm_leave: Option<GuildId>,
    hold_ack: Option<ChannelId>,
    pub lightbox: Option<Lightbox>,
    pub search_field: TextEdit,
    pub search: Option<search::Search>,
    pub pins_open: bool,
    pub highlight: Option<MessageId>,
    jump: Option<Jump>,
    pub context: Option<ContextTarget>,
    pub profile: Option<discidium_core::model::UserId>,
    pub react_picker: Option<MessageId>,
    pub friends_tab: crate::snapshot::FriendsTab,
    pub completion: Option<completion::Completion>,
    completion_key: Option<(String, (usize, usize))>,
    completion_dismissed: Option<usize>,
    unread_from: Option<MessageId>,
    pub confirm_delete: Option<MessageId>,
    pub notice: Option<String>,
    seen_version: Option<u64>,
    last_draft: String,
    last_typing: Option<Instant>,
    save_on_connect: bool,
    connected_once: bool,
    token: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextTarget {
    Guild(GuildId),
    Channel(ChannelId),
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

pub struct Backend {
    pub runtime: Handle,
    pub wake: Wake,
    pub keychain: bool,
    pub notifications: bool,
    pub activity: Activity,
    pub fetch_images: bool,
    pub settings: Store,
    pub cookies: Option<PathBuf>,
    pub replay: Option<FakeDiscord>,
    pub recorder: Option<Arc<Recorder>>,
    pub web_app: Option<String>,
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
    pub silent_typing: Arc<SilentTyping>,
    pub dnd_idle: Arc<DndIdle>,
    pub platform_indicators: bool,
    pub compact: bool,
    pub desktop_notifications: bool,
    pub images: Images,
    pub games: Games,
    started: Instant,
    title: String,
    scratch: TextEdit,
    parked: Vec<ClientScreen>,
    keychain_writable: bool,
    properties: ClientProperties,
    transport: Option<Transport>,
    awaiting_build: Option<Vec<PendingSession>>,
}

impl State {
    pub fn new(backend: Backend) -> Self {
        let (inbox_tx, inbox) = channel();
        let properties = ClientProperties::detect();
        let transport = Transport::browser(
            &Arc::new(cookies::open(backend.cookies.clone())),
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
        let saved = backend.settings.load();
        let mut state = Self {
            backend,
            inbox_tx,
            inbox,
            screen: Screen::Starting,
            silent_typing: Arc::new(SilentTyping::new(saved.silent_typing)),
            dnd_idle: Arc::new(DndIdle::new(DndIdleSettings {
                enabled: saved.dnd_idle,
                idle_after: saved.idle_after(),
                push_while_idle: saved.push_while_idle,
            })),
            platform_indicators: saved.platform_indicators,
            compact: saved.compact,
            desktop_notifications: saved.desktop_notifications,
            images,
            games: Games::new(saved.share_games),
            started: Instant::now(),
            title: String::new(),
            scratch: TextEdit::new(""),
            parked: Vec::new(),
            keychain_writable: true,
            properties,
            transport: transport.clone(),
            awaiting_build: None,
        };
        if let Some(page) = state.backend.web_app.clone()
            && let Some(transport) = transport
        {
            state.awaiting_build = Some(Vec::new());
            web_build::look_up(
                &state.backend.runtime,
                transport,
                page,
                state.inbox_tx.clone(),
                Arc::clone(&state.backend.wake),
            );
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
            state.screen = Screen::Login(Box::new(LoginForm::new(None)));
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

    pub fn login_form_mut(&mut self) -> Option<&mut LoginForm> {
        match &mut self.screen {
            Screen::Login(form) => Some(form),
            Screen::Starting | Screen::Client(_) => None,
        }
    }

    pub fn poll(&mut self, tx: &mut Tx) -> bool {
        let mut changed = false;
        while let Ok(message) = self.inbox.try_recv() {
            changed = true;
            self.receive(message);
        }
        if let Screen::Client(client) = &self.screen
            && client.connection == ConnectionState::Connected
        {
            self.games.fetch_detectable(
                &client.session,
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
        let Some(client) = self.client_mut() else {
            return changed;
        };
        client.notice_draft();
        if let Some(switcher) = client.switcher.as_mut() {
            changed |= switcher.refresh(&client.session.cache());
        }
        if let Some(channel) = client.channel
            && client.hold_ack != Some(channel)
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
        let messages = snapshot
            .channel
            .iter()
            .flat_map(|channel| &channel.messages);
        let wanted: Vec<(String, f32)> =
            snapshot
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
                .chain(client.composer.pills().filter_map(|(_, tag)| {
                    let inner = tag.strip_prefix('<')?.strip_suffix('>')?;
                    crate::markdown::Emoji::parse(inner).map(|emoji| emoji.url())
                }))
                .chain(snapshot.guilds().filter_map(|guild| guild.icon.clone()))
                .chain(snapshot.members.iter().filter_map(|row| match row {
                    crate::snapshot::MemberRow::Member { avatar, .. } => avatar.clone(),
                    crate::snapshot::MemberRow::Group { .. } => None,
                }))
                .chain(
                    snapshot
                        .channels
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
                    messages
                        .clone()
                        .filter_map(|message| message.avatar.clone()),
                )
                .map(|url| (url, AVATAR_PT))
                .chain(
                    messages
                        .clone()
                        .flat_map(|message| &message.formatted.emojis)
                        .map(|(_, _, emoji)| (emoji.url(), 48.0)),
                )
                .chain(
                    messages
                        .clone()
                        .flat_map(|message| &message.stickers)
                        .map(|(_, url)| (url.clone(), 160.0)),
                )
                .chain(
                    messages
                        .clone()
                        .flat_map(|message| &message.reactions)
                        .filter_map(|reaction| reaction.image.clone())
                        .map(|url| (url, 48.0)),
                )
                .chain(
                    messages
                        .flat_map(|message| {
                            message
                                .attachments
                                .iter()
                                .filter_map(|attachment| attachment.preview.as_ref())
                                .chain(message.embeds.iter().flat_map(|embed| {
                                    embed.image.iter().chain(embed.thumbnail.iter())
                                }))
                        })
                        .chain(client.lightbox.iter().map(|lightbox| &lightbox.image))
                        .map(|preview| {
                            let longest = preview.width.max(preview.height);
                            (
                                preview.url.clone(),
                                f32::from(u16::try_from(longest).unwrap_or(u16::MAX)),
                            )
                        }),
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
                    self.screen = Screen::Login(Box::new(LoginForm::new(None)));
                }
                for (index, account) in accounts.into_iter().enumerate() {
                    self.start_session(account, false, index == 0);
                }
            }
            Inbox::WebBuild(build) => {
                if let Some(build) = build {
                    self.properties.client_build_number = build;
                }
                for pending in self.awaiting_build.take().unwrap_or_default() {
                    self.start_session(pending.account, pending.save_on_connect, pending.activate);
                }
            }
            Inbox::Client { session, event } => self.client_event(session, event),
            Inbox::OpenChannel(channel) => self.reveal_channel(channel),
            Inbox::Avatar { url, bytes } => self.images.loaded(url, bytes),
            Inbox::Detectable(list) => self.games.detectable(list),
            Inbox::Processes(processes) => {
                if self.games.observe(&processes, unix_ms()) {
                    self.push_activities();
                }
            }
        }
    }

    fn client_event(&mut self, session: SessionId, event: ClientEvent) {
        let keychain = self.backend.keychain;
        let notifications = self.backend.notifications
            && self.desktop_notifications
            && !self.dnd_idle.suppresses_notifications();
        let dnd_idle = Arc::clone(&self.dnd_idle);
        if let ClientEvent::Gateway(gateway) = &event
            && matches!(gateway.as_ref(), Event::UserSettingsProtoUpdate(_))
        {
            self.push_activities();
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
        client.receive_search(&event);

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
                let mut form = LoginForm::new(Some(reason.clone()));
                form.adding = !self.parked.is_empty();
                self.screen = Screen::Login(Box::new(form));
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
            self.push_activities();
        }
    }

    pub fn login(&mut self) {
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
        if let Some(waiting) = &mut self.awaiting_build {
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
        config.middleware.push(Arc::clone(&self.silent_typing) as _);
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
                let mut form = LoginForm::new(Some(error.to_string()));
                form.adding = !self.parked.is_empty();
                self.screen = Screen::Login(Box::new(form));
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
            settings_open: false,
            draft: Draft::Message,
            menu: None,
            status_menu: false,
            status_field: TextEdit::new(""),

            switcher: None,
            revealed: std::collections::BTreeSet::new(),
            open_folders: std::collections::BTreeSet::new(),
            drafts: std::collections::BTreeMap::new(),

            join: None,
            confirm_leave: None,
            hold_ack: None,
            lightbox: None,
            search_field: TextEdit::new(""),
            search: None,
            pins_open: false,
            highlight: None,
            jump: None,
            context: None,
            profile: None,

            react_picker: None,

            friends_tab: crate::snapshot::FriendsTab::default(),

            completion: None,
            completion_key: None,
            completion_dismissed: None,

            unread_from: None,

            confirm_delete: None,
            notice: None,
            seen_version: None,
            last_draft: String::new(),
            last_typing: None,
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
                self.push_activities();
            }
        }
    }

    pub fn add_account(&mut self) {
        if let Screen::Client(mut current) = std::mem::replace(&mut self.screen, Screen::Starting) {
            current.status_menu = false;
            self.parked.push(*current);
        }
        let mut form = LoginForm::new(None);

        form.adding = true;
        self.screen = Screen::Login(Box::new(form));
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
        self.push_activities();
    }

    pub fn other_accounts(&self) -> impl Iterator<Item = &ClientScreen> {
        self.parked.iter()
    }

    pub fn logout(&mut self) {
        self.screen = match self.parked.pop() {
            Some(mut next) => {
                next.status_menu = false;
                next.refresh();
                Screen::Client(Box::new(next))
            }
            None => Screen::Login(Box::new(LoginForm::new(None))),
        };
        self.save_accounts();
    }
}

impl ClientScreen {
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
        self.draft = Draft::Message;
    }

    fn open(&mut self, channel: ChannelId) {
        if self.channel != Some(channel) {
            self.leave_channel();
        }
        self.settings_open = false;
        self.draft = Draft::Message;
        self.menu = None;
        self.confirm_delete = None;
        self.channel = Some(channel);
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
        self.last_typing = None;
        self.refresh();
        self.session.ack(channel);
        self.load_open_channel();
    }

    fn load_open_channel(&self) {
        let Some(channel) = self.channel else {
            return;
        };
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
                if let Some(message) = view.messages.iter().find(|message| message.id == id) {
                    tx.scroll_center(message.key.clone());
                    self.highlight = Some(id);
                    self.jump = None;
                    return true;
                }
                let Some(channel) = self.channel else {
                    self.jump = None;
                    return false;
                };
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

    fn update_completion(&mut self) {
        let key = (self.composer.text.clone(), self.composer.range());
        if self.completion_key.as_ref() == Some(&key) {
            return;
        }
        self.completion_key = Some(key);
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
        self.composer.replace_with_pill(
            completion.start..completion.end,
            item.tag.clone(),
            &item.label,
        );
        self.composer.insert(" ");
        self.composer.focused = true;
    }

    fn notice_draft(&mut self) {
        self.update_completion();
        if self.composer.text == self.last_draft {
            return;
        }
        self.last_draft.clone_from(&self.composer.text);
        let Some(channel) = self.channel else {
            return;
        };
        if self.composer.text.trim().is_empty() {
            return;
        }
        let now = Instant::now();
        if self
            .last_typing
            .is_some_and(|sent| now.duration_since(sent) < TYPING_REPEAT)
        {
            return;
        }
        self.last_typing = Some(now);
        self.session.start_typing(channel);
    }
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

pub mod completion;
mod messages;
mod navigation;
mod plugins;
pub mod search;
#[cfg(test)]
mod tests;
