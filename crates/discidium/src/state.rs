use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use discidium_core::model::gateway::Event;
use discidium_core::model::{ChannelId, GuildId, MessageId};
use discidium_core::{
    Account, AccountKind, ClientEvent, ConnectionState, Session, SessionConfig, SessionId,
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
use crate::{keychain, notify};

const TYPING_REPEAT: Duration = Duration::from_secs(8);
const WATCHING: Duration = Duration::from_mins(2);
const IDLE_CHOICES: [u64; 5] = [1, 5, 10, 15, 30];

pub type Wake = Arc<dyn Fn() + Send + Sync>;

pub enum Inbox {
    Client {
        session: SessionId,
        event: ClientEvent,
    },
    StoredAccount(Option<Account>),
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
}

impl LoginForm {
    fn new(error: Option<String>) -> Self {
        let mut token = TextEdit::new("").secure();
        token.focused = true;
        Self {
            token,
            bot: false,
            error,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Draft {
    Message,
    Reply { id: MessageId, author: String },
    Edit { id: MessageId },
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
    pub switcher: Option<Switcher>,
    pub revealed: std::collections::BTreeSet<MessageId>,
    pub confirm_delete: Option<MessageId>,
    pub notice: Option<String>,
    seen_version: Option<u64>,
    last_draft: String,
    last_typing: Option<Instant>,
    save_on_connect: bool,
    connected_once: bool,
    token: String,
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
    pub replay: Option<FakeDiscord>,
    pub recorder: Option<Arc<Recorder>>,
}

pub struct State {
    backend: Backend,
    inbox_tx: Sender<Inbox>,
    inbox: Receiver<Inbox>,
    pub screen: Screen,
    pub silent_typing: Arc<SilentTyping>,
    pub dnd_idle: Arc<DndIdle>,
    pub platform_indicators: bool,
    pub images: Images,
    pub games: Games,
    started: Instant,
    scratch: TextEdit,
}

impl State {
    pub fn new(backend: Backend) -> Self {
        let (inbox_tx, inbox) = channel();
        let images = Images::new(
            backend.runtime.clone(),
            inbox_tx.clone(),
            Arc::clone(&backend.wake),
            backend.fetch_images,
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
            images,
            games: Games::new(saved.share_games),
            started: Instant::now(),
            scratch: TextEdit::new(""),
        };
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
            && client.is_watching(channel)
        {
            client.session.ack(channel);
        }
        if client.connection == ConnectionState::Connected {
            let now = Instant::now();
            let last_input = activity.last_activity(rune::last_input(), started, now);
            if let Some(wanted) = dnd_idle.tick(now, last_input, unix_ms())
                && let Err(error) = client.session.update_presence(|presence| {
                    presence.status = wanted.status;
                    presence.afk = wanted.afk;
                    presence.since = wanted.since;
                })
            {
                warn!(%error, "could not update the presence");
            }
        }
        if dnd_idle.settings().enabled {
            tx.wake_after(Duration::from_secs(15));
        }
        let stale = client.seen_version != Some(client.session.cache().version());
        let typing = client
            .snapshot
            .channel
            .as_ref()
            .is_some_and(|channel| channel.typing.is_some());
        if stale || typing {
            client.refresh();
            changed = true;
        }
        if client
            .snapshot
            .channel
            .as_ref()
            .is_some_and(|channel| channel.typing.is_some())
        {
            tx.wake_after(Duration::from_secs(1));
        }
        if changed {
            self.request_images();
        }
        changed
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
        let wanted: Vec<(String, f32)> = snapshot
            .me
            .iter()
            .filter_map(|me| me.avatar.clone())
            .chain(
                snapshot
                    .guilds
                    .iter()
                    .filter_map(|guild| guild.icon.clone()),
            )
            .chain(
                snapshot
                    .channels
                    .iter()
                    .filter_map(|item| item.avatar.clone()),
            )
            .chain(
                messages
                    .clone()
                    .filter_map(|message| message.avatar.clone()),
            )
            .map(|url| (url, AVATAR_PT))
            .chain(
                messages
                    .flat_map(|message| &message.attachments)
                    .filter_map(|attachment| attachment.preview.as_ref())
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
            Inbox::StoredAccount(Some(account)) => self.start_session(account, false),
            Inbox::StoredAccount(None) => {
                if matches!(self.screen, Screen::Starting) {
                    self.screen = Screen::Login(Box::new(LoginForm::new(None)));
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
        let notifications = self.backend.notifications && !self.dnd_idle.suppresses_notifications();
        let dnd_idle = Arc::clone(&self.dnd_idle);
        let Some(client) = self.client_mut() else {
            return;
        };
        if client.session.id() != session {
            return;
        }
        if let ClientEvent::Gateway(gateway) = &event
            && let Event::MessageCreate(message) = gateway.as_ref()
            && notifications
            && !client.is_watching(message.channel_id)
            && let Some(alert) = notify::alert_for(&client.session.cache(), message)
        {
            notify::post(alert);
        }
        if let ClientEvent::DmOpened { channel } = &event {
            let channel = *channel;
            self.reveal_channel(channel);
            return;
        }
        if let ClientEvent::RequestFailed { action, error } = &event {
            client.notice = Some(format!("Couldn't {action}: {error}"));
        }
        let ClientEvent::Connection(connection) = event else {
            return;
        };
        match &connection {
            ConnectionState::Connected => {
                client.connected_once = true;
                dnd_idle.reset_sent();
                if client.save_on_connect && keychain {
                    client.save_on_connect = false;
                    keychain::save(client.session.kind(), client.session_token());
                }
            }
            ConnectionState::Failed { reason } if !client.connected_once => {
                let reason = reason.clone();
                self.screen = Screen::Login(Box::new(LoginForm::new(Some(reason))));
                return;
            }
            ConnectionState::Failed { .. }
            | ConnectionState::Connecting
            | ConnectionState::Reconnecting { .. } => {}
        }
        client.connection = connection;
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
        self.start_session(Account { kind, token }, true);
    }

    pub fn toggle_bot(&mut self) {
        if let Some(form) = self.login_form_mut() {
            form.bot = !form.bot;
        }
    }

    fn start_session(&mut self, account: Account, save_on_connect: bool) {
        let token = account.token.clone();
        let mut config = SessionConfig::new(account);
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
                self.screen = Screen::Login(Box::new(LoginForm::new(Some(error.to_string()))));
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
            switcher: None,
            revealed: std::collections::BTreeSet::new(),
            confirm_delete: None,
            notice: None,
            seen_version: None,
            last_draft: String::new(),
            last_typing: None,
            save_on_connect,
            connected_once: false,
            token,
        };
        self.screen = Screen::Client(Box::new(client));
    }

    pub fn logout(&mut self) {
        if self.backend.keychain {
            keychain::forget();
        }
        self.screen = Screen::Login(Box::new(LoginForm::new(None)));
    }

    pub fn select_home(&mut self) {
        if let Some(client) = self.client_mut() {
            client.place = Place::Home;
            client.channel = None;
            client.refresh();
        }
    }

    pub fn select_guild(&mut self, guild: GuildId) {
        let Some(client) = self.client_mut() else {
            return;
        };
        client.place = Place::Guild(guild);
        client.channel = None;
        client.refresh();
        let first = client
            .snapshot
            .channels
            .iter()
            .find(|item| item.openable)
            .map(|item| item.id);
        if let Some(first) = first {
            client.open(first);
        }
    }

    pub fn select_channel(&mut self, channel: ChannelId) {
        if let Some(client) = self.client_mut() {
            client.open(channel);
        }
    }

    pub fn send(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(channel) = client.channel else {
            return;
        };
        let content = client.composer.text.trim().to_owned();
        client.composer.clear();
        client.last_draft.clear();
        client.last_typing = None;
        if content.is_empty() {
            return;
        }
        let reply_to = match std::mem::replace(&mut client.draft, Draft::Message) {
            Draft::Edit { id } => {
                client.session.edit_message(channel, id, content);
                client.refresh();
                return;
            }
            Draft::Reply { id, .. } => Some(id),
            Draft::Message => None,
        };
        if client
            .session
            .send_message(channel, content, reply_to)
            .is_none()
        {
            warn!("tried to send before the session was ready");
        }
        client.refresh();
    }

    pub fn toggle_message_menu(&mut self, message: MessageId) {
        if let Some(client) = self.client_mut() {
            client.menu = (client.menu != Some(message)).then_some(message);
            client.confirm_delete = None;
        }
    }

    pub fn reply_to(&mut self, message: MessageId) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(author) = client.message(message).map(|item| item.author.clone()) else {
            return;
        };
        client.menu = None;
        client.draft = Draft::Reply {
            id: message,
            author,
        };
        client.composer.focused = true;
    }

    pub fn start_edit(&mut self, message: MessageId) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(raw) = client.message(message).map(|item| item.raw.clone()) else {
            return;
        };
        client.menu = None;
        client.draft = Draft::Edit { id: message };
        client.composer = TextEdit::new(raw);
        client.composer.focused = true;
        client.last_draft.clone_from(&client.composer.text);
    }

    pub fn delete(&mut self, message: MessageId) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(channel) = client.channel else {
            return;
        };
        if client.confirm_delete == Some(message) {
            client.menu = None;
            client.confirm_delete = None;
            client.session.delete_message(channel, message);
        } else {
            client.confirm_delete = Some(message);
        }
    }

    pub fn cancel_draft(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        if matches!(client.draft, Draft::Edit { .. }) {
            client.composer.clear();
            client.last_draft.clear();
        }
        client.draft = Draft::Message;
    }

    pub fn escape(&mut self) -> bool {
        let Some(client) = self.client_mut() else {
            return false;
        };
        if client.switcher.take().is_some() {
            return true;
        }
        if client.menu.take().is_some() {
            client.confirm_delete = None;
            return true;
        }
        if client.draft == Draft::Message {
            return false;
        }
        self.cancel_draft();
        true
    }

    pub fn toggle_reaction(&mut self, message: MessageId, index: usize) {
        let Some(client) = self.client() else {
            return;
        };
        let Some(channel) = client.channel else {
            return;
        };
        let Some(reaction) = client
            .message(message)
            .and_then(|item| item.reactions.get(index))
        else {
            return;
        };
        client
            .session
            .toggle_reaction(channel, message, &reaction.emoji, reaction.me);
    }

    pub fn edit_last(&mut self) -> bool {
        let Some(client) = self.client() else {
            return false;
        };
        if !client.composer.text.is_empty() || client.draft != Draft::Message {
            return false;
        }
        let Some(last) = client
            .snapshot
            .channel
            .as_ref()
            .and_then(|channel| channel.messages.iter().rev().find(|message| message.own))
            .map(|message| message.id)
        else {
            return false;
        };
        self.start_edit(last);
        true
    }

    pub fn reveal_spoilers(&mut self, message: MessageId) {
        if let Some(client) = self.client_mut() {
            client.revealed.insert(message);
        }
    }

    pub fn retry(&mut self, message: MessageId) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let (Some(channel), Some(content)) = (
            client.channel,
            client.message(message).map(|item| item.raw.clone()),
        ) else {
            return;
        };
        client.session.discard_failed(channel, message);
        if client
            .session
            .send_message(channel, content, None)
            .is_none()
        {
            warn!("tried to resend before the session was ready");
        }
        client.refresh();
    }

    pub fn discard(&mut self, message: MessageId) {
        let Some(client) = self.client_mut() else {
            return;
        };
        if let Some(channel) = client.channel {
            client.session.discard_failed(channel, message);
            client.refresh();
        }
    }

    pub fn open_dm(&mut self, user: discidium_core::model::UserId) {
        if let Some(client) = self.client_mut() {
            client.menu = None;
            client.session.open_dm(user);
        }
    }

    pub fn upload(&mut self, paths: Vec<std::path::PathBuf>) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(channel) = client.channel else {
            return;
        };
        if paths.is_empty()
            || !client
                .snapshot
                .channel
                .as_ref()
                .is_some_and(|view| view.can_send)
        {
            return;
        }
        let content = client.composer.text.trim().to_owned();
        client.composer.clear();
        client.last_draft.clear();
        client.session.send_files(channel, content, paths);
    }

    pub fn toggle_status_menu(&mut self) {
        if let Some(client) = self.client_mut() {
            client.status_menu = !client.status_menu;
        }
    }

    pub fn set_status(&mut self, status: discidium_core::model::Status) {
        let Some(client) = self.client_mut() else {
            return;
        };
        client.status_menu = false;
        if let Err(error) = client
            .session
            .update_presence(|presence| presence.status = status)
        {
            warn!(%error, "could not change the status");
        }
    }

    pub fn toggle_switcher(&mut self) {
        if let Some(client) = self.client_mut() {
            client.switcher = match client.switcher.take() {
                Some(_) => None,
                None => {
                    let mut switcher = Switcher::new();
                    switcher.refresh(&client.session.cache());
                    Some(switcher)
                }
            };
        }
    }

    pub fn switcher_field(&mut self) -> &mut TextEdit {
        match &mut self.screen {
            Screen::Client(client) => match &mut client.switcher {
                Some(switcher) => &mut switcher.query,
                None => &mut self.scratch,
            },
            Screen::Starting | Screen::Login(_) => &mut self.scratch,
        }
    }

    pub fn step_switcher(&mut self, down: bool) {
        if let Some(switcher) = self
            .client_mut()
            .and_then(|client| client.switcher.as_mut())
        {
            switcher.step(down);
        }
    }

    pub fn pick(&mut self, channel: Option<ChannelId>) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let Some(channel) = channel.or_else(|| client.switcher.as_ref()?.chosen()) else {
            return;
        };
        client.switcher = None;
        self.reveal_channel(channel);
    }

    pub fn shortcut(&mut self, event: &rune::KeyEvent) -> bool {
        if event.key == rune::Key::Command('k') {
            self.toggle_switcher();
            return true;
        }
        event.key == rune::Key::Escape && self.escape()
    }

    pub fn dismiss_notice(&mut self) {
        if let Some(client) = self.client_mut() {
            client.notice = None;
        }
    }

    pub fn load_older(&mut self) {
        if let Some(client) = self.client()
            && let Some(channel) = client.channel
        {
            client.session.load_history(channel);
        }
    }

    pub fn toggle_silent_typing(&mut self) {
        self.silent_typing
            .set_enabled(!self.silent_typing.is_enabled());
        self.save_settings();
    }

    pub fn toggle_settings(&mut self) {
        if let Some(client) = self.client_mut() {
            client.settings_open = !client.settings_open;
        }
    }

    pub fn toggle_platform_indicators(&mut self) {
        self.platform_indicators = !self.platform_indicators;
        self.save_settings();
    }

    pub fn toggle_game_activity(&mut self) {
        self.games.sharing = !self.games.sharing;
        self.save_settings();
        self.push_activities();
    }

    fn push_activities(&mut self) {
        let activities = self.games.activities();
        if let Some(client) = self.client()
            && let Err(error) = client
                .session
                .update_presence(|presence| presence.activities = activities)
        {
            warn!(%error, "could not update the game activity");
        }
    }

    pub fn toggle_dnd_idle(&mut self) {
        self.dnd_idle
            .update_settings(|settings| settings.enabled = !settings.enabled);
        self.save_settings();
    }

    pub fn toggle_idle_pushes(&mut self) {
        self.dnd_idle
            .update_settings(|settings| settings.push_while_idle = !settings.push_while_idle);
        self.save_settings();
    }

    pub fn cycle_idle_timeout(&mut self) {
        self.dnd_idle.update_settings(|settings| {
            let minutes = settings.idle_after.as_secs() / 60;
            let next = IDLE_CHOICES
                .iter()
                .copied()
                .find(|choice| *choice > minutes)
                .unwrap_or(IDLE_CHOICES[0]);
            settings.idle_after = Duration::from_mins(next);
        });
        self.save_settings();
    }

    fn save_settings(&self) {
        let dnd = self.dnd_idle.settings();
        self.backend.settings.save(&Settings {
            silent_typing: self.silent_typing.is_enabled(),
            platform_indicators: self.platform_indicators,
            share_games: self.games.sharing,
            dnd_idle: dnd.enabled,
            idle_minutes: dnd.idle_after.as_secs() / 60,
            push_while_idle: dnd.push_while_idle,
        });
    }

    fn reveal_channel(&mut self, channel: ChannelId) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let guild = client
            .session
            .cache()
            .channel(channel)
            .and_then(|channel| channel.guild_id);
        client.place = guild.map_or(Place::Home, Place::Guild);
        client.open(channel);
        rune_notify::bring_to_front();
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
            self.place,
            self.channel,
            Instant::now(),
            &ZonedDateTime::now(),
        );
        drop(cache);
        self.seen_version = Some(version);
        self.snapshot = snapshot;
    }

    fn open(&mut self, channel: ChannelId) {
        self.settings_open = false;
        self.draft = Draft::Message;
        self.menu = None;
        self.confirm_delete = None;
        self.channel = Some(channel);
        self.composer = TextEdit::new("");
        self.composer.focused = true;
        self.last_draft.clear();
        self.last_typing = None;
        self.refresh();
        self.session.ack(channel);
        let needs_history = self
            .snapshot
            .channel
            .as_ref()
            .is_some_and(|view| !view.history_loaded);
        if needs_history {
            self.session.load_history(channel);
        }
    }

    fn notice_draft(&mut self) {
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

#[cfg(test)]
mod tests;
