use std::collections::{BTreeMap, BTreeSet};

use discidium_core::model::gateway::Event;
use discidium_core::model::{ChannelId, GuildId, MessageId, UserId, UserSettings};
use discidium_core::{Account, AccountKind, ClientEvent, ConnectionState, SessionId};

use super::last_place::Arrival;
use super::offline;
use super::polls::PollDraft;
use super::posts::PostDialog;
use super::recording::VoiceNote;
use super::unsent::{Keeping, Unsent, interrupted};
use super::{AccountSource, ClientScreen, Screen, State};
use crate::images::AVATAR_PT;
use crate::settings::Address;
use crate::snapshot::AVATAR_SIZE;
use crate::switcher::Errand;
use crate::{keychain, notify};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedAccount {
    pub account: Account,
    pub name: Option<String>,
    pub picture: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownAccount {
    pub parked: Option<usize>,
    pub name: String,
    pub picture: Option<String>,
    pub seed: u64,
    pub bot: bool,
    pub suffix: Option<String>,
}

pub(super) struct Kept {
    warm: Option<offline::Warm>,
    place: Address,
    friends_tab: crate::snapshot::FriendsTab,
    history: super::history::History,
    last_channels: BTreeMap<GuildId, ChannelId>,
    open_folders: BTreeSet<i64>,
    drafts: BTreeMap<ChannelId, Unsent>,
    posts: BTreeMap<ChannelId, Box<PostDialog>>,
    polls: BTreeMap<ChannelId, PollDraft>,
    messages: Vec<(MessageId, discidium_core::Unsent)>,
    voice_note: Option<VoiceNote>,
    keeping: Keeping,
    bot_settings: Option<UserSettings>,
}

pub(super) struct Parked {
    pub saved: SavedAccount,
    pub kept: Option<Kept>,
}

impl From<SavedAccount> for Parked {
    fn from(saved: SavedAccount) -> Self {
        Self { saved, kept: None }
    }
}

impl Parked {
    pub(super) fn warm(&self) -> Option<Box<offline::Saved>> {
        let saved = self.kept.as_ref()?.warm.as_ref()?.try_recv().ok()?;
        let me = saved.cache.me()?;
        (me.id == self.user_id()? && me.bot == (self.saved.account.kind == AccountKind::Bot))
            .then_some(saved)
    }

    pub(super) fn user_id(&self) -> Option<UserId> {
        let kept = self.kept.as_ref().and_then(|kept| kept.keeping.account);
        kept.or_else(|| self.saved.account.user_id())
    }
}

impl ClientScreen {
    fn user_id(&self) -> Option<UserId> {
        let kept = self.kept.as_ref().and_then(|kept| kept.keeping.account);
        let known = self.keeping.account.or(kept);
        known
            .or_else(|| self.session.cache().me().map(|me| me.id))
            .or_else(|| self.account().account.user_id())
    }

    pub(super) fn signing_in(&self) -> bool {
        self.source == AccountSource::Waiting && self.save_on_connect
    }

    pub(super) fn account(&self) -> SavedAccount {
        SavedAccount {
            account: Account {
                kind: self.session.kind(),
                token: self.token.clone(),
            },
            name: self.name.clone(),
            picture: self.picture.clone(),
        }
    }

    fn set_aside(mut self, warm: Option<offline::Warm>) -> Parked {
        if let Some(kept) = self.kept.take() {
            return Parked {
                saved: self.account(),
                kept: Some(kept),
            };
        }
        let place = self.last_place();
        self.leave_channel();
        self.manage.close();
        let bot_settings = (self.session.kind() == AccountKind::Bot)
            .then(|| self.session.cache().settings().clone());
        let messages = self
            .session
            .cache()
            .unsent()
            .map(|(nonce, unsent)| (nonce, interrupted(unsent.clone())))
            .collect();
        Parked {
            saved: self.account(),
            kept: Some(Kept {
                warm,
                place,
                friends_tab: self.friends_tab,
                history: self.history,
                last_channels: self.last_channels,
                open_folders: self.open_folders,
                drafts: self.drafts,
                posts: self.manage.unposted,
                polls: self.polls,
                messages,
                voice_note: self.voice_note,
                keeping: self.keeping.set_aside(),
                bot_settings,
            }),
        }
    }

    pub(super) fn pick_up(&mut self, arrival: Option<Arrival>) {
        let first = self.source == AccountSource::Waiting;
        let preview = self.source == AccountSource::Provisional;
        self.source = if self.online() {
            AccountSource::Live
        } else {
            AccountSource::Saved
        };
        if preview {
            self.reconcile_landing(arrival);
            return;
        }
        let Some(kept) = self.kept.take() else {
            match arrival.filter(|_| first) {
                Some(Arrival::At(place)) => self.return_to(place),
                Some(Arrival::LatestConversation) => self.await_conversations(),
                Some(Arrival::Asking) => self.open_switcher(Errand::Visit, ""),
                None => {}
            }
            if !self.online() {
                if matches!(arrival, Some(Arrival::LatestConversation)) {
                    self.conversations_restored();
                }
                self.source = AccountSource::Provisional;
            }
            return;
        };
        self.friends_tab = kept.friends_tab;
        self.history = kept.history;
        self.last_channels = kept.last_channels;
        self.open_folders = kept.open_folders;
        self.drafts = kept.drafts;
        self.manage.unposted = kept.posts;
        self.polls = kept.polls;
        self.session.restore_unsent(kept.messages);
        self.voice_note = kept.voice_note;
        self.keeping = kept.keeping;
        if let Some(settings) = kept.bot_settings {
            self.session.keep_settings(settings);
        }
        self.return_to(kept.place);
    }

    pub(super) fn learn_face(&mut self) -> bool {
        let face = self.session.cache().me().map(|me| {
            (
                Some(me.display_name().to_owned()),
                me.avatar_url(AVATAR_SIZE),
            )
        });
        let Some((name, picture)) = face else {
            return false;
        };
        let changed = name != self.name || picture != self.picture;
        self.name = name;
        self.picture = picture;
        changed
    }
}

impl State {
    pub(super) fn everyone(&self) -> impl Iterator<Item = &ClientScreen> {
        self.client().into_iter().chain(self.behind.as_deref())
    }

    pub fn accounts(&self) -> Vec<KnownAccount> {
        let current = self.client().map(|client| (None, client.account()));
        let pool = self.windows.parked();
        let parked = pool.iter().enumerate();
        let mut accounts: Vec<_> = current
            .into_iter()
            .chain(parked.map(|(index, other)| (Some(index), other.saved.clone())))
            .map(|(parked, saved)| self.recognise(parked, saved))
            .collect();
        accounts.sort_by_cached_key(|account| {
            let saved = account.parked.is_none_or(|index| {
                pool.get(index)
                    .is_some_and(|other| other.saved.name.is_some())
            });
            let name = saved.then(|| account.name.to_lowercase());
            (!saved, name, account.seed, account.bot)
        });
        let mut names = BTreeMap::new();
        for account in &accounts {
            names
                .entry(account.name.clone())
                .or_insert_with(BTreeSet::new)
                .insert(account.seed);
        }
        for account in &mut accounts {
            if let Some(ids) = names.get(&account.name).filter(|ids| ids.len() > 1) {
                let tail = account.seed % 10_000;
                let collision = ids
                    .iter()
                    .any(|id| *id != account.seed && id % 10_000 == tail);
                account.suffix = Some(if collision {
                    account.seed.to_string()
                } else {
                    format!("{tail:04}")
                });
            }
        }
        accounts
    }

    fn recognise(&self, parked: Option<usize>, saved: SavedAccount) -> KnownAccount {
        let SavedAccount {
            account,
            mut name,
            mut picture,
        } = saved;
        let id = match parked {
            Some(index) => self.windows.parked().get(index).and_then(Parked::user_id),
            None => self.client().and_then(ClientScreen::user_id),
        };
        if name.is_none()
            && let Some(client) = self.client()
            && let Some(user) = id.and_then(|id| client.session.cache().user(id).cloned())
        {
            name = Some(user.display_name().to_owned());
            picture = user.avatar_url(AVATAR_SIZE);
        }
        KnownAccount {
            parked,
            name: name.unwrap_or_else(|| "Another account".to_owned()),
            picture,
            seed: id.map_or(0, discidium_core::model::UserId::get),
            bot: account.kind == AccountKind::Bot,
            suffix: None,
        }
    }

    pub(super) fn account_pictures(&self) -> Vec<(String, f32)> {
        let shown = self
            .client()
            .is_some_and(|client| client.user_card.is_some() || client.managing_accounts);
        if !shown {
            return Vec::new();
        }
        self.accounts()
            .into_iter()
            .filter_map(|account| Some((account.picture?, AVATAR_PT)))
            .collect()
    }

    pub fn manage_accounts(&mut self, open: bool) {
        if let Some(client) = self.client_mut() {
            client.user_card = None;
            client.managing_accounts = open;
        }
    }

    pub fn log_out_of(&mut self, parked: Option<usize>) {
        match parked {
            None => self.logout(),
            Some(index) => {
                if let Some(gone) = self.windows.take(index) {
                    self.forget_account(gone.user_id());
                    self.save_accounts();
                }
            }
        }
    }

    fn forget_account(&mut self, account: Option<UserId>) {
        if let Some(account) = account {
            self.forget_unsent(account);
            self.forget_cached(account);
            self.stores.last_places.borrow_mut().forget(account);
            self.change_settings(|settings| {
                settings.chosen_landings.remove(&account);
            });
        }
    }

    pub(super) fn finish_replacement(&mut self) {
        let Some(old) = self.replacing.take() else {
            return;
        };
        if let Some(client) = self.client_mut()
            && client.session.cache().me().is_some_and(|me| {
                Some(me.id) == old.user_id()
                    && me.bot == (old.saved.account.kind == AccountKind::Bot)
            })
        {
            client.kept = old.kept;
        } else {
            self.windows.parked_mut().push(old);
        }
    }

    pub(super) fn cancel_replacement(&mut self) {
        if let Some(old) = self.replacing.take() {
            self.windows.parked_mut().push(old);
        }
    }

    pub fn has_other_accounts(&self) -> bool {
        self.behind.is_some() || !self.windows.parked().is_empty()
    }

    pub(super) fn track_accounts(&self) {
        let mut accounts = Vec::new();
        let mut pending = None;
        let mut track = |saved: SavedAccount, signing_in: bool| {
            if signing_in {
                pending = Some(saved.account);
            } else {
                accounts.push(saved);
            }
        };
        for client in self.everyone() {
            track(client.account(), client.signing_in());
        }
        if let Some(opening) = &self.opening {
            track(opening.saved.clone(), false);
        }
        for waiting in self.awaiting_properties.iter().flatten() {
            track(waiting.account.saved.clone(), waiting.save_on_connect);
        }
        if let Some(previous) = &self.replacing {
            accounts.push(previous.saved.clone());
        }
        self.windows.track(accounts, pending);
    }

    pub(super) fn save_accounts(&self) {
        self.track_accounts();
        if self.backend.keychain && self.keychain_writable {
            keychain::save(self.windows.saved());
        }
    }

    fn clear_account_media(&mut self) {
        self.music.clear();
        self.stop_listening();
        self.listening = super::listening::Desk::default();
        self.call_screen = super::stage::CallScreen::default();
    }

    pub(super) fn set_current_aside(&mut self) -> Option<Parked> {
        self.save_unsent();
        if self.call().is_some() {
            self.leave_voice();
        }
        let current = match std::mem::replace(&mut self.screen, Screen::Starting) {
            Screen::Client(client) => Some(client),
            Screen::Starting | Screen::Login(_) => self.behind.take(),
        };
        let current = current?;
        self.clear_account_media();
        for parked in self.windows.parked_mut().iter_mut() {
            if let Some(kept) = &mut parked.kept {
                kept.warm = None;
            }
        }
        let warm = self
            .stores
            .offline
            .as_ref()
            .map(|store| store.park(&current));
        Some(current.set_aside(warm))
    }

    pub(super) fn background_event(
        &mut self,
        session: SessionId,
        event: &ClientEvent,
        notifications: bool,
    ) {
        let arrival = matches!(event, ClientEvent::Connection(ConnectionState::Connected))
            .then(|| self.arrival(session))
            .flatten();
        let Some(client) = self
            .behind
            .as_deref_mut()
            .filter(|client| client.session.id() == session)
        else {
            return;
        };
        if let ClientEvent::Gateway(gateway) = event
            && let Event::MessageCreate(message) = gateway.as_ref()
            && notifications
            && !client.is_undisturbed()
            && let Some(alert) =
                notify::alert_for(&client.session.cache(), message, &client.today())
        {
            notify::post(alert, self.windows.id, session);
        }
        let ClientEvent::Connection(connection) = event else {
            return;
        };
        client.connection = connection.clone();
        match connection {
            ConnectionState::Connected => {
                client.pick_up(arrival);
                client.load_open_channel();
                if client.learn_face() || std::mem::take(&mut client.save_on_connect) {
                    self.save_accounts();
                }
                self.load_unsent(session);
                self.report_presence();
            }
            ConnectionState::Failed { .. }
                if client.source == AccountSource::Waiting
                    || client.session.credentials_rejected() =>
            {
                if client.session.credentials_rejected() {
                    let id = client.session.cache().me().map(|me| me.id);
                    if let Some(id) = id {
                        self.forget_cached(id);
                    }
                }
                self.behind = None;
                self.save_accounts();
            }
            ConnectionState::Failed { .. }
            | ConnectionState::Connecting
            | ConnectionState::Reconnecting { .. } => {}
        }
    }

    pub fn add_account(&mut self) {
        if let Screen::Client(mut current) = std::mem::replace(&mut self.screen, Screen::Starting) {
            current.user_card = None;
            current.managing_accounts = false;
            self.behind = Some(current);
        }
        self.show_login(None);
    }

    pub fn cancel_add_account(&mut self) {
        if let Some(previous) = self.behind.take() {
            self.screen = Screen::Client(previous);
        } else {
            let next = self.windows.parked_mut().pop();
            if let Some(next) = next {
                self.start_saved(next, None);
            }
        }
    }

    pub fn switch_account(&mut self, index: usize) {
        let Some(next) = self.windows.take(index) else {
            return;
        };
        self.start_saved(next, Some(index));
        self.save_accounts();
    }

    pub fn logout(&mut self) {
        if self.call_here().is_some() {
            self.leave_voice();
        }
        self.discard_recording();
        self.clear_account_media();
        self.forget_account(self.client().and_then(ClientScreen::user_id));
        self.images.set_cache(None);
        self.screen = Screen::Starting;
        let next = self.windows.parked_mut().pop();
        match next {
            Some(next) => self.start_saved(next, None),
            None => self.show_login(None),
        }
        self.save_accounts();
    }
}
