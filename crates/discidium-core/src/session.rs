use std::collections::{BTreeMap, BTreeSet};
use std::convert::Infallible;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use discidium_gateway::{AttentionFeed, Config as GatewayConfig, Gateway, GatewayEvent};
use discidium_http::{
    Auth, Client, CommandScope, Config as HttpConfig, CreateMessage, Endpoint, Response,
};
use discidium_model::gateway::{Command, Event, PresenceUpdate};
use discidium_model::traffic::Tap;
use discidium_model::{
    ChannelId, ChannelKind, GuildId, Message, MessageId, ReactionEmoji, StickerItem, UserId,
};
use discidium_net::Transport;
use discidium_net::client as wreq;
use tokio::runtime::Handle;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender, unbounded_channel};
use tracing::debug;

use crate::middleware::{self, Middleware, Outbound};
use crate::{
    Account, AccountKind, Cache, Capabilities, CaptchaSolver, ClientEvent, ClientProperties,
    ConnectionState, Liveness,
};

const HISTORY_PAGE: u8 = 50;
const ACK_BATCH: usize = 100;

pub type SessionId = u64;

static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoints {
    pub api: String,
    pub gateway: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            api: "https://discord.com/api".to_owned(),
            gateway: "wss://gateway.discord.gg".to_owned(),
        }
    }
}

#[derive(Clone)]
pub struct SessionConfig {
    pub account: Account,
    pub endpoints: Endpoints,
    pub properties: ClientProperties,
    pub middleware: Vec<Arc<dyn Middleware>>,
    pub tap: Option<Arc<dyn Tap>>,
    pub presence: Option<PresenceUpdate>,
    pub compress: bool,
    pub transport: Option<Transport>,
    pub liveness: Arc<Liveness>,
    pub solve_captcha: Option<CaptchaSolver>,
    pub goodbye: Option<mpsc::Sender<Infallible>>,
}

impl SessionConfig {
    pub fn new(account: Account) -> Self {
        Self {
            account,
            endpoints: Endpoints::default(),
            properties: ClientProperties::detect(),
            middleware: Vec::new(),
            tap: None,
            presence: None,
            compress: true,
            transport: None,
            liveness: Arc::default(),
            solve_captcha: None,
            goodbye: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplyTo {
    pub message: MessageId,
    pub ping: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchScope {
    Mentions,
    Guild(GuildId),
    Channel(ChannelId),
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("blocked by the {by} plugin")]
    Blocked { by: String },
    #[error(transparent)]
    Http(#[from] discidium_http::Error),
    #[error(transparent)]
    Gateway(#[from] discidium_gateway::Closed),
    #[error("could not describe this client to Discord: {0}")]
    Properties(#[from] serde_json::Error),
    #[error("could not set up networking: {0}")]
    Network(#[from] wreq::Error),
    #[error("could not read the game list: {0}")]
    GameList(serde_json::Error),
    #[error("{0} is empty")]
    EmptyFile(String),
    #[error("could not read {name}: {error}")]
    UnreadableFile { name: String, error: std::io::Error },
    #[error("Discord did not say where to upload the file")]
    NoUploadTarget,
    #[error("Discord sent favorites this version can't read")]
    UnreadableFavorites,
    #[error("the settings keep changing somewhere else")]
    SettingsKeepChanging,
    #[error("Discord doesn't store that many favorites")]
    TooManyFavorites,
    #[error(transparent)]
    CaptchaFailed(#[from] crate::LoginError),
    #[error("cancelled")]
    Cancelled,
    #[error("start a session from inside a tokio runtime")]
    NoRuntime,
}

struct Audience {
    connection: ConnectionState,
    subscribers: Vec<UnboundedSender<ClientEvent>>,
}

struct Shared {
    kind: AccountKind,
    http: Client,
    middleware: Vec<Arc<dyn Middleware>>,
    cache: RwLock<Cache>,
    audience: Mutex<Audience>,
    loading_history: Mutex<BTreeSet<ChannelId>>,
    loading_pins: Mutex<BTreeSet<ChannelId>>,
    asked_commands: Mutex<BTreeMap<CommandScope, Option<Instant>>>,
    presence: Mutex<PresenceUpdate>,
    sent_presence: Mutex<Option<PresenceUpdate>>,
    typing: Mutex<Option<outgoing::Typing>>,
    watched: Mutex<Option<members::Watched>>,
    reactors: Mutex<reactors::Queue>,
    frecency: tokio::sync::Mutex<()>,
    emoji_uses_save: Mutex<Option<tokio::task::AbortHandle>>,
    gif_categories: tokio::sync::OnceCell<gifs::GifOverview>,
    ack_token: Mutex<Option<serde_json::Value>>,
    gateway_session: Mutex<Option<String>>,
    checks: servers::Checks,
    solve_captcha: Option<CaptchaSolver>,
    line: voice::Line,
    calls: calls::Lines,
    theater: stream::Theater,
    locale: &'static str,
}

impl Shared {
    fn finish_history(&self, channel: ChannelId) {
        self.loading_history
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&channel);
    }

    fn publish(&self, event: &ClientEvent) {
        let mut audience = self.audience.lock().unwrap_or_else(PoisonError::into_inner);
        if let ClientEvent::Connection(connection) = event {
            audience.connection.clone_from(connection);
        }
        audience
            .subscribers
            .retain(|subscriber| subscriber.send(event.clone()).is_ok());
    }

    fn saving_emoji_uses(&self) -> std::sync::MutexGuard<'_, Option<tokio::task::AbortHandle>> {
        self.emoji_uses_save
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn network_type(&self) -> Option<String> {
        (self.kind == AccountKind::User).then(|| "unknown".to_owned())
    }

    fn cache(&self) -> RwLockReadGuard<'_, Cache> {
        self.cache.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn cache_mut(&self) -> RwLockWriteGuard<'_, Cache> {
        self.cache.write().unwrap_or_else(PoisonError::into_inner)
    }

    async fn request(&self, endpoint: Endpoint) -> Result<Response, Error> {
        let mut outbound = Outbound::Rest(endpoint);
        middleware::run(&self.middleware, &mut outbound).map_err(|by| Error::Blocked { by })?;
        let Outbound::Rest(endpoint) = outbound else {
            return Err(Error::Blocked {
                by: "a plugin that turned a request into a gateway command".to_owned(),
            });
        };
        Ok(self.http.execute(&endpoint).await?)
    }

    async fn request_or_report(self: Arc<Self>, endpoint: Endpoint, action: &'static str) {
        if let Err(error) = self.request(endpoint).await {
            self.publish(&ClientEvent::RequestFailed {
                action: action.to_owned(),
                error: error.to_string(),
            });
        }
    }
}

#[derive(Clone)]
pub struct Session {
    id: SessionId,
    gateway: Gateway,
    shared: Arc<Shared>,
    runtime: Handle,
}

impl Session {
    pub fn start(config: SessionConfig) -> Result<Self, Error> {
        let runtime = Handle::try_current().map_err(|_outside| Error::NoRuntime)?;
        let kind = config.account.kind;
        let version = kind.api_version();
        let presence = config.presence.clone().unwrap_or(PresenceUpdate {
            since: None,
            activities: Vec::new(),
            status: discidium_model::Status::Online,
            afk: false,
        });
        let mut identify =
            Outbound::Gateway(Command::Identify(Box::new(config.properties.identify(
                &config.account,
                config.presence.clone(),
                &config.liveness,
            )?)));
        middleware::run(&config.middleware, &mut identify).map_err(|by| Error::Blocked { by })?;
        let Outbound::Gateway(Command::Identify(identify)) = identify else {
            return Err(Error::Blocked {
                by: "a plugin that replaced the identify payload".to_owned(),
            });
        };

        let auth = match kind {
            AccountKind::User => Auth::User(config.account.token.clone()),
            AccountKind::Bot => Auth::Bot(config.account.token.clone()),
        };
        let transport = match (config.transport, kind) {
            (Some(transport), _) => transport,
            (None, AccountKind::User) => {
                Transport::browser(&Arc::default(), &config.properties.accept_language())?
            }
            (None, AccountKind::Bot) => Transport::bot()?,
        };
        let http = Client::new(HttpConfig {
            base_url: format!("{}/v{version}", config.endpoints.api.trim_end_matches('/')),
            auth,
            transport: transport.clone(),
            headers: {
                let properties = config.properties.clone();
                let liveness = Arc::clone(&config.liveness);
                Arc::new(move || properties.headers(kind, &liveness))
            },
            tap: config.tap.clone(),
            max_retries: 3,
        });

        let mut gateway_config = GatewayConfig::new(
            config.endpoints.gateway,
            version,
            *identify,
            transport.clone(),
        );
        gateway_config.compress = config.compress;
        gateway_config.tap = config.tap;
        gateway_config.goodbye = config.goodbye;
        let line = voice::Line::new(runtime.clone(), transport);
        if kind == AccountKind::User {
            gateway_config.attention = Some(AttentionFeed {
                updates: config.liveness.subscribe(),
                in_call: line.in_call.subscribe(),
                launch_id: config.properties.launch_id.clone(),
            });
        }
        let shared = Arc::new(Shared {
            kind,
            http,
            middleware: config.middleware,
            cache: RwLock::new(Cache::default()),
            audience: Mutex::new(Audience {
                connection: ConnectionState::Connecting,
                subscribers: Vec::new(),
            }),
            loading_history: Mutex::new(BTreeSet::new()),
            loading_pins: Mutex::new(BTreeSet::new()),
            asked_commands: Mutex::new(BTreeMap::new()),
            presence: Mutex::new(presence),
            sent_presence: Mutex::new(None),
            typing: Mutex::new(None),
            watched: Mutex::new(None),
            reactors: Mutex::default(),
            frecency: tokio::sync::Mutex::default(),
            emoji_uses_save: Mutex::default(),
            gif_categories: tokio::sync::OnceCell::new(),
            ack_token: Mutex::new(None),
            gateway_session: Mutex::new(None),
            checks: servers::Checks::default(),
            solve_captcha: config.solve_captcha.filter(|_| kind == AccountKind::User),
            line,
            calls: calls::Lines::default(),
            theater: stream::Theater::default(),
            locale: config.properties.discord_locale(),
        });
        let access = Arc::clone(&shared);
        let (gateway, events) = {
            let _entered = runtime.enter();
            Gateway::spawn_when(async move {
                if kind == AccountKind::Bot
                    && let Some(intents) = &mut gateway_config.identify.intents
                {
                    *intents |= bot::allowed_intents(&access).await;
                }
                gateway_config
            })
        };
        let _ = shared.line.gateway.set(gateway.downgrade());
        runtime.spawn(pump(events, Arc::clone(&shared)));
        Ok(Self {
            id: NEXT_SESSION.fetch_add(1, Ordering::Relaxed),
            gateway,
            shared,
            runtime,
        })
    }

    pub const fn id(&self) -> SessionId {
        self.id
    }

    pub fn kind(&self) -> AccountKind {
        self.shared.kind
    }

    pub fn capabilities(&self) -> Capabilities {
        self.shared.kind.capabilities()
    }

    pub fn subscribe(&self) -> UnboundedReceiver<ClientEvent> {
        let (sender, receiver) = unbounded_channel();
        let mut audience = self
            .shared
            .audience
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let _ = sender.send(ClientEvent::Connection(audience.connection.clone()));
        audience.subscribers.push(sender);
        drop(audience);
        receiver
    }

    pub fn cache(&self) -> RwLockReadGuard<'_, Cache> {
        self.shared.cache()
    }

    pub fn send_message(
        &self,
        channel: ChannelId,
        content: String,
        reply_to: Option<ReplyTo>,
    ) -> Option<MessageId> {
        self.post_now(channel, content, Vec::new(), reply_to)
    }

    pub fn send_sticker(
        &self,
        channel: ChannelId,
        sticker: StickerItem,
        reply_to: Option<ReplyTo>,
    ) -> Option<MessageId> {
        self.post_now(channel, String::new(), vec![sticker], reply_to)
    }

    fn post_now(
        &self,
        channel: ChannelId,
        content: String,
        stickers: Vec<StickerItem>,
        reply_to: Option<ReplyTo>,
    ) -> Option<MessageId> {
        let (nonce, sending) = self.post(channel, content, stickers, reply_to)?;
        self.runtime.spawn(sending);
        Some(nonce)
    }

    fn post(
        &self,
        channel: ChannelId,
        content: String,
        stickers: Vec<StickerItem>,
        reply_to: Option<ReplyTo>,
    ) -> Option<(
        MessageId,
        impl Future<Output = Result<(), String>> + Send + use<>,
    )> {
        let nonce = MessageId::from_timestamp_ms(now_ms());
        let sticker_ids = stickers
            .iter()
            .filter_map(|sticker| Some(sticker.id?.to_string()))
            .collect();
        if !self
            .shared
            .cache_mut()
            .add_pending(channel, nonce, content.clone(), stickers)
        {
            return None;
        }
        self.stop_typing(channel);
        let reply = self.reply(channel, reply_to);
        let shared = Arc::clone(&self.shared);
        let sending = async move {
            let endpoint = Endpoint::CreateMessage {
                channel,
                message: CreateMessage {
                    mobile_network_type: shared.network_type(),
                    content,
                    nonce: Some(nonce.to_string()),
                    tts: false,
                    flags: 0,
                    message_reference: reply.reference,
                    allowed_mentions: reply.allowed_mentions,
                    attachments: Vec::new(),
                    sticker_ids,
                    poll: None,
                },
            };
            let sent = match shared.request(endpoint).await {
                Ok(response) => response.json::<Message>().map_err(Error::from),
                Err(error) => Err(error),
            };
            match sent {
                Ok(message) => {
                    let id = message.id;
                    shared.cache_mut().confirm_sent(message);
                    shared.publish(&ClientEvent::MessageSent { channel, nonce, id });
                    Ok(())
                }
                Err(error) => {
                    shared.note_slow_mode(channel, &error);
                    let error = error.to_string();
                    shared
                        .cache_mut()
                        .fail_pending(channel, nonce, error.clone());
                    shared.publish(&ClientEvent::SendFailed {
                        channel,
                        nonce,
                        error: error.clone(),
                    });
                    Err(error)
                }
            }
        };
        Some((nonce, sending))
    }

    pub fn edit_message(&self, channel: ChannelId, message: MessageId, content: String) {
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            let endpoint = Endpoint::EditMessage {
                channel,
                message,
                content,
            };
            match shared.request(endpoint).await {
                Ok(response) => match response.json::<Message>() {
                    Ok(edited) => shared.cache_mut().confirm_sent(edited),
                    Err(error) => debug!(%error, "edited message did not parse"),
                },
                Err(error) => shared.publish(&ClientEvent::RequestFailed {
                    action: "edit the message".to_owned(),
                    error: error.to_string(),
                }),
            }
        });
    }

    pub fn delete_message(&self, channel: ChannelId, message: MessageId) {
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            match shared
                .request(Endpoint::DeleteMessage { channel, message })
                .await
            {
                Ok(_) => shared.cache_mut().remove_message(channel, message),
                Err(error) => shared.publish(&ClientEvent::RequestFailed {
                    action: "delete the message".to_owned(),
                    error: error.to_string(),
                }),
            }
        });
    }

    pub fn mark_guild_read(&self, guild: GuildId) {
        let read_states = {
            let mut cache = self.shared.cache_mut();
            let unread = cache.unread_in_guild(guild);
            for (channel, _) in &unread {
                cache.mark_read(*channel);
            }
            unread
        };
        if !self.capabilities().server_read_state {
            return;
        }
        for batch in read_states.chunks(ACK_BATCH) {
            self.background_request(
                Endpoint::AckBulk {
                    read_states: batch.to_vec(),
                },
                "mark the server as read",
            );
        }
    }

    pub fn set_guild_alerts(&self, guild: GuildId, level: u8) {
        self.shared.cache_mut().set_guild_alerts(guild, level);
        if self.capabilities().server_read_state {
            self.background_request(
                Endpoint::UpdateGuildSettings {
                    guild,
                    settings: serde_json::json!({ "message_notifications": level }),
                },
                "change the server's notifications",
            );
        }
    }

    pub fn set_guild_muted(&self, guild: GuildId, muted: bool) {
        self.shared.cache_mut().set_guild_muted(guild, muted);
        if self.capabilities().server_read_state {
            self.background_request(
                Endpoint::UpdateGuildSettings {
                    guild,
                    settings: muted_settings(muted),
                },
                "change the server's notifications",
            );
        }
    }

    pub fn set_channel_muted(&self, guild: GuildId, channel: ChannelId, muted: bool) {
        self.shared.cache_mut().set_channel_muted(channel, muted);
        if self.capabilities().server_read_state {
            self.background_request(
                Endpoint::UpdateGuildSettings {
                    guild,
                    settings: serde_json::json!({
                        "channel_overrides": { channel.to_string(): muted_settings(muted) },
                    }),
                },
                "change the channel's notifications",
            );
        }
    }

    pub fn mark_unread(&self, channel: ChannelId, from: MessageId) {
        let before = MessageId::new(from.get().saturating_sub(1));
        self.shared.cache_mut().mark_unread(channel, before);
        if self.capabilities().server_read_state {
            self.background_request(
                Endpoint::MarkUnread {
                    channel,
                    message: before,
                },
                "mark the message unread",
            );
        }
    }

    pub fn set_custom_status(&self, text: Option<String>) {
        let text = text.filter(|text| !text.trim().is_empty());
        self.shared.cache_mut().set_custom_status(text);
        if !self.capabilities().search {
            return;
        }
        self.save_status("change the custom status");
    }

    pub fn save_chosen_status(&self, status: discidium_model::Status, ends_ms: Option<u64>) {
        self.shared.cache_mut().set_saved_status(status, ends_ms);
        if self.capabilities().search {
            self.save_status("change your status");
        }
    }

    pub fn set_status(
        &self,
        status: discidium_model::Status,
        ends_ms: Option<u64>,
    ) -> Result<(), Error> {
        self.save_chosen_status(status, ends_ms);
        self.update_presence(|presence| presence.status = status)
    }

    pub fn keep_settings(&self, settings: discidium_model::UserSettings) {
        self.shared.cache_mut().set_settings(settings);
    }

    fn save_status(&self, action: &'static str) {
        let settings = self.cache().settings().status_only().to_proto();
        self.background_request(
            Endpoint::UpdateSettingsProto {
                kind: 1,
                settings,
                based_on: None,
            },
            action,
        );
    }

    pub fn set_collapsed(&self, guild: GuildId, category: ChannelId, collapsed: bool) {
        self.shared.cache_mut().set_collapsed(category, collapsed);
        if self.capabilities().server_read_state {
            self.background_request(
                Endpoint::UpdateGuildSettings {
                    guild,
                    settings: serde_json::json!({
                        "channel_overrides": { category.to_string(): { "collapsed": collapsed } },
                    }),
                },
                "save the collapsed category",
            );
        }
    }

    pub fn close_dm(&self, channel: ChannelId) {
        self.background_request(Endpoint::CloseDm { channel }, "close the conversation");
    }

    pub fn join_thread(&self, thread: ChannelId) {
        self.background_request(Endpoint::JoinThread { thread }, "join the thread");
    }

    pub fn start_thread(&self, channel: ChannelId, message: MessageId, name: String) {
        let announcement = self
            .cache()
            .channel(channel)
            .is_some_and(|channel| channel.kind == ChannelKind::Announcement);
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            let started = shared
                .request(Endpoint::StartThread {
                    channel,
                    message,
                    announcement,
                    name,
                })
                .await;
            match started.and_then(|response| {
                response
                    .json::<discidium_model::Channel>()
                    .map_err(Error::from)
            }) {
                Ok(thread) => {
                    let id = thread.id;
                    let mut cache = shared.cache_mut();
                    let me = cache.me().map(|me| me.id);
                    if let Some(guild) = thread.guild_id {
                        cache.add_threads(
                            guild,
                            std::slice::from_ref(&thread),
                            &[discidium_model::ThreadMember {
                                id: Some(id),
                                user_id: me,
                            }],
                        );
                    }
                    drop(cache);
                    shared.publish(&ClientEvent::ChannelOpened { channel: id });
                }
                Err(error) => shared.publish(&ClientEvent::RequestFailed {
                    action: "start the thread".to_owned(),
                    error: error.to_string(),
                }),
            }
        });
    }

    pub fn leave_guild(&self, guild: GuildId) {
        self.background_request(Endpoint::LeaveGuild { guild }, "leave the server");
    }

    pub fn accept_friend(&self, user: UserId) {
        self.background_request(Endpoint::AcceptFriend { user }, "accept the friend request");
    }

    pub fn block(&self, user: UserId) {
        self.background_request(Endpoint::BlockUser { user }, "block them");
    }

    pub fn request_friend(&self, username: String) {
        self.background_request(
            Endpoint::RequestFriend { username },
            "send the friend request",
        );
    }

    pub fn remove_relationship(&self, user: UserId) {
        self.background_request(
            Endpoint::RemoveRelationship { user },
            "update the friend list",
        );
    }

    fn background_request(&self, endpoint: Endpoint, action: &'static str) {
        let shared = Arc::clone(&self.shared);
        self.runtime
            .spawn(shared.request_or_report(endpoint, action));
    }

    pub fn toggle_reaction(
        &self,
        channel: ChannelId,
        message: MessageId,
        emoji: &ReactionEmoji,
        remove: bool,
    ) {
        let emoji = emoji.route();
        let endpoint = if remove {
            Endpoint::RemoveReaction {
                channel,
                message,
                emoji,
            }
        } else {
            Endpoint::AddReaction {
                channel,
                message,
                emoji,
            }
        };
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            if let Err(error) = shared.request(endpoint).await {
                shared.publish(&ClientEvent::RequestFailed {
                    action: "react".to_owned(),
                    error: error.to_string(),
                });
            }
        });
    }

    pub fn open_dm(&self, recipient: UserId) {
        let existing = self.cache().direct_channel(recipient);
        match existing {
            Some(channel) => self.shared.publish(&ClientEvent::ChannelOpened { channel }),
            None => self.open_conversation(vec![recipient]),
        }
    }

    pub fn open_conversation(&self, recipients: Vec<UserId>) {
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            match profiles::conversation(&shared, recipients).await {
                Ok(channel) => shared.publish(&ClientEvent::ChannelOpened { channel }),
                Err(error) => shared.publish(&ClientEvent::RequestFailed {
                    action: "open the conversation".to_owned(),
                    error: error.to_string(),
                }),
            }
        });
    }

    pub fn discard_failed(&self, channel: ChannelId, nonce: MessageId) {
        self.shared.cache_mut().remove_message(channel, nonce);
    }

    pub fn search(&self, scope: SearchScope, query: String) {
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            #[derive(serde::Deserialize)]
            struct Found {
                total_results: u32,
                messages: Vec<Vec<serde_json::Value>>,
            }
            let endpoint = match scope {
                SearchScope::Mentions => Endpoint::GetMentions,
                SearchScope::Guild(guild) => Endpoint::SearchGuild {
                    guild,
                    content: query.clone(),
                },
                SearchScope::Channel(channel) => Endpoint::SearchChannel {
                    channel,
                    content: query.clone(),
                },
            };
            let event = match shared.request(endpoint).await {
                Ok(response) if scope == SearchScope::Mentions => {
                    let messages = mentions(&response.body);
                    ClientEvent::SearchResults {
                        scope,
                        query,
                        total: u32::try_from(messages.len()).unwrap_or(u32::MAX),
                        messages,
                    }
                }
                Ok(response) => match serde_json::from_str::<Found>(&response.body) {
                    Ok(found) => {
                        let messages: Vec<Message> = found
                            .messages
                            .into_iter()
                            .filter_map(|group| {
                                let hit = group
                                    .iter()
                                    .find(|item| {
                                        item.get("hit") == Some(&serde_json::Value::Bool(true))
                                    })
                                    .or_else(|| group.first())?;
                                serde_json::from_value(hit.clone()).ok()
                            })
                            .collect();
                        ClientEvent::SearchResults {
                            scope,
                            query,
                            total: found.total_results,
                            messages,
                        }
                    }
                    Err(_) => ClientEvent::SearchFailed {
                        scope,
                        query,
                        error: "Discord is still indexing these messages. Try again soon."
                            .to_owned(),
                    },
                },
                Err(error) => ClientEvent::SearchFailed {
                    scope,
                    query,
                    error: error.to_string(),
                },
            };
            shared.publish(&event);
        });
    }

    pub fn load_forum(&self, forum: ChannelId) {
        let Some(guild) = self
            .cache()
            .channel(forum)
            .and_then(|channel| channel.guild_id)
        else {
            return;
        };
        let endpoint = if self.capabilities().search {
            Endpoint::ForumPosts { channel: forum }
        } else {
            Endpoint::ActiveThreads { guild }
        };
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            #[derive(serde::Deserialize)]
            struct Posts {
                #[serde(default, deserialize_with = "discidium_model::lenient::vec")]
                threads: Vec<discidium_model::Channel>,
                #[serde(default, deserialize_with = "discidium_model::lenient::vec")]
                members: Vec<discidium_model::ThreadMember>,
                #[serde(default, deserialize_with = "discidium_model::lenient::vec")]
                most_recent_messages: Vec<Message>,
            }
            match shared.request(endpoint).await {
                Ok(response) => {
                    let posts: Posts = serde_json::from_str(&response.body).unwrap_or(Posts {
                        threads: Vec::new(),
                        members: Vec::new(),
                        most_recent_messages: Vec::new(),
                    });
                    let mut cache = shared.cache_mut();
                    cache.add_threads(guild, &posts.threads, &posts.members);
                    for latest in &posts.most_recent_messages {
                        cache.note_reply(latest);
                    }
                    cache.mark_forum_loaded(forum);
                }
                Err(error) => {
                    shared.cache_mut().mark_forum_loaded(forum);
                    shared.publish(&ClientEvent::RequestFailed {
                        action: "load the forum posts".to_owned(),
                        error: error.to_string(),
                    });
                }
            }
            shared.publish(&ClientEvent::ForumLoaded { channel: forum });
        });
    }

    pub fn load_around(&self, channel: ChannelId, around: MessageId) {
        let first_load = self
            .shared
            .loading_history
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(channel);
        if !first_load {
            return;
        }
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            let loaded = shared
                .request(Endpoint::GetMessagesAround {
                    channel,
                    around,
                    limit: HISTORY_PAGE,
                })
                .await;
            match loaded {
                Ok(response) => {
                    let messages: Vec<Message> =
                        serde_json::from_str::<Vec<serde_json::Value>>(&response.body)
                            .unwrap_or_default()
                            .into_iter()
                            .filter_map(|item| serde_json::from_value(item).ok())
                            .collect();
                    shared.cache_mut().show_around(channel, messages);
                    shared.finish_history(channel);
                    shared.publish(&ClientEvent::HistoryLoaded { channel });
                }
                Err(error) => {
                    shared.finish_history(channel);
                    shared.publish(&ClientEvent::HistoryFailed {
                        channel,
                        error: error.to_string(),
                    });
                }
            }
        });
    }

    pub fn history_loading(&self, channel: ChannelId) -> bool {
        self.shared
            .loading_history
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&channel)
    }

    pub fn jump_to_present(&self, channel: ChannelId) {
        self.shared.cache_mut().reset_messages(channel);
        self.load_history(channel);
    }

    pub fn load_latest_reply(&self, thread: ChannelId) {
        if self.kind() != AccountKind::Bot || !self.shared.cache_mut().ask_latest_reply(thread) {
            return;
        }
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            let endpoint = Endpoint::GetMessages {
                channel: thread,
                before: None,
                limit: 1,
            };
            let loaded = match shared.request(endpoint).await {
                Ok(response) => response.json::<Vec<Message>>().map_err(Error::from),
                Err(error) => Err(error),
            };
            match loaded {
                Ok(messages) => {
                    if let Some(latest) = messages.first() {
                        shared.cache_mut().note_reply(latest);
                        shared.publish(&ClientEvent::LatestReplyLoaded { thread });
                    }
                }
                Err(error) => debug!(%error, %thread, "could not load the latest reply"),
            }
        });
    }

    pub fn load_history(&self, channel: ChannelId) {
        let (before, reached_start) =
            self.cache()
                .messages(channel)
                .map_or((None, false), |messages| {
                    let before = messages
                        .history_loaded
                        .then(|| messages.oldest_sent())
                        .flatten();
                    (before, messages.reached_start)
                });
        if reached_start {
            return;
        }
        let first_load = self
            .shared
            .loading_history
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(channel);
        if !first_load {
            return;
        }
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            let endpoint = Endpoint::GetMessages {
                channel,
                before,
                limit: HISTORY_PAGE,
            };
            let loaded = match shared.request(endpoint).await {
                Ok(response) => serde_json::from_str::<Vec<serde_json::Value>>(&response.body)
                    .map(|items| {
                        items
                            .into_iter()
                            .filter_map(|item| serde_json::from_value::<Message>(item).ok())
                            .collect::<Vec<_>>()
                    })
                    .map_err(|error| Error::Http(discidium_http::Error::Decode(error))),
                Err(error) => Err(error),
            };
            match loaded {
                Ok(messages) => {
                    let reached_start = messages.len() < usize::from(HISTORY_PAGE);
                    shared
                        .cache_mut()
                        .merge_history(channel, messages, reached_start);
                    shared.finish_history(channel);
                    shared.publish(&ClientEvent::HistoryLoaded { channel });
                }
                Err(error) => {
                    shared.finish_history(channel);
                    shared.publish(&ClientEvent::HistoryFailed {
                        channel,
                        error: error.to_string(),
                    });
                }
            }
        });
    }

    pub fn presence(&self) -> PresenceUpdate {
        self.shared
            .presence
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn update_presence(&self, change: impl FnOnce(&mut PresenceUpdate)) -> Result<(), Error> {
        let presence = {
            let mut presence = self
                .shared
                .presence
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            change(&mut presence);
            presence.clone()
        };
        self.send_command(Command::PresenceUpdate(presence))
    }

    pub fn send_command(&self, command: Command) -> Result<(), Error> {
        let mut outbound = Outbound::Gateway(command);
        middleware::run(&self.shared.middleware, &mut outbound)
            .map_err(|by| Error::Blocked { by })?;
        match outbound {
            Outbound::Gateway(command) => {
                if let Command::PresenceUpdate(presence) = &command {
                    let mut sent = self
                        .shared
                        .sent_presence
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner);
                    if sent.as_ref() == Some(presence) {
                        return Ok(());
                    }
                    *sent = Some(presence.clone());
                    drop(sent);
                    if self.kind() == AccountKind::Bot {
                        self.shared.cache_mut().set_own_presence(presence);
                    }
                }
                Ok(self.gateway.send(command)?)
            }
            Outbound::Rest(endpoint) => {
                let shared = Arc::clone(&self.shared);
                self.runtime.spawn(async move {
                    if let Err(error) = shared.http.execute(&endpoint).await {
                        debug!(%error, "rewritten request failed");
                    }
                });
                Ok(())
            }
        }
    }

    pub async fn request(&self, endpoint: Endpoint) -> Result<Response, Error> {
        self.shared.request(endpoint).await
    }
}

async fn pump(mut events: UnboundedReceiver<GatewayEvent>, shared: Arc<Shared>) {
    while let Some(event) = events.recv().await {
        match event {
            GatewayEvent::Dispatch { event, .. } => {
                if matches!(&event, Event::Unknown { name, .. } if name == "READY") {
                    shared.publish(&ClientEvent::Connection(ConnectionState::Failed {
                        reason: "Discord sent a READY this version can't read. Record the session with --record and report it.".to_owned(),
                    }));
                    continue;
                }
                if let Event::Unknown { name, .. } = &event
                    && let Some(error) = interaction_problem(name)
                {
                    shared.publish(&ClientEvent::RequestFailed {
                        action: "finish that".to_owned(),
                        error: error.to_owned(),
                    });
                }
                if let Event::Unknown { name, data } = &event
                    && name == "INTERACTION_MODAL_CREATE"
                    && let Ok(form) = serde_json::from_str(data.get())
                {
                    shared.publish(&ClientEvent::FormOpened(Arc::new(form)));
                }
                let ready = matches!(event, Event::Ready(_) | Event::Resumed);
                if let Event::Ready(details) = &event {
                    *shared
                        .sent_presence
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner) = None;
                    shared
                        .asked_commands
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .clear();
                    *shared
                        .gateway_session
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner) = Some(details.session_id.clone());
                }
                if let Event::Ready(details) = &event
                    && let Some(current) = details
                        .sessions
                        .iter()
                        .find(|session| {
                            session.session_id.as_deref() == Some(details.session_id.as_str())
                        })
                        .or_else(|| details.sessions.first())
                {
                    shared
                        .presence
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .status = current.status;
                }
                shared.cache_mut().apply(&event);
                voice::observe(&shared, &event);
                calls::observe(&shared, &event);
                stream::observe(&shared, &event);
                shared.publish(&ClientEvent::Gateway(Arc::new(event)));
                if ready {
                    shared.publish(&ClientEvent::Connection(ConnectionState::Connected));
                }
            }
            GatewayEvent::Disconnected { reason, .. } => {
                shared.publish(&ClientEvent::Connection(ConnectionState::Reconnecting {
                    reason,
                }));
            }
            GatewayEvent::Fatal { code, reason } => {
                let reason = match code {
                    4004 => "Discord rejected the token".to_owned(),
                    4013 | 4014 => format!(
                        "Discord rejected the bot's intents ({reason}). Enable the message content intent in the developer portal."
                    ),
                    _ => reason,
                };
                shared.publish(&ClientEvent::Connection(ConnectionState::Failed { reason }));
            }
        }
    }
}

fn interaction_problem(event: &str) -> Option<&'static str> {
    (event == "INTERACTION_FAILURE").then_some("the app didn't respond")
}

fn mentions(body: &str) -> Vec<Message> {
    serde_json::from_str::<Vec<serde_json::Value>>(body)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|message| serde_json::from_value(message).ok())
        .collect()
}

fn muted_settings(muted: bool) -> serde_json::Value {
    if muted {
        serde_json::json!({
            "muted": true,
            "mute_config": { "selected_time_window": -1, "end_time": null },
        })
    } else {
        serde_json::json!({ "muted": false })
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

mod bot;
mod calls;
mod favorites;
mod frecency;
mod gifs;
mod groups;
mod interact;
mod members;
mod notes;
mod outgoing;
mod people;
mod polls;
mod posts;
mod profile;
mod profiles;
mod reactors;
mod servers;
mod stickers;
mod stream;
mod voice;
pub use calls::CallRefusal;
pub use gifs::{Gif, GifCategory, GifOverview, GifQuery, GifResults};
pub use outgoing::{OutgoingFile, VoiceMessage};
pub use people::PeopleSearch;
pub use polls::NewPoll;
pub use posts::PostDraft;
pub use profile::{Picture, ProfileChanges};
pub use profiles::SendFailure;
pub use servers::{ActionId, CheckRequest, ServerEvent};
pub use stream::{CallVideo, Feed, Refusal, StreamStage, StreamState};
pub use voice::{CallAudio, CallEnd, CallState};

#[cfg(test)]
mod tests;
