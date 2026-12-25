use std::collections::{BTreeMap, BTreeSet};

use discidium_core::model::gateway::Event;
use discidium_core::model::{ChannelId, GuildId, MessageId, UserId, UserSettings};
use discidium_core::{Account, AccountKind, ClientEvent, ConnectionState, SessionId};

use super::last_place::Arrival;
use super::polls::PollDraft;
use super::posts::PostDialog;
use super::recording::VoiceNote;
use super::unsent::{Keeping, Unsent, interrupted};
use super::{ClientScreen, Screen, State};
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
}

pub(super) struct Kept {
    place: Address,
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
    fn user_id(&self) -> Option<UserId> {
        let kept = self.kept.as_ref().and_then(|kept| kept.keeping.account);
        kept.or_else(|| self.saved.account.user_id())
    }
}

impl ClientScreen {
    fn user_id(&self) -> Option<UserId> {
        let kept = self.kept.as_ref().and_then(|kept| kept.keeping.account);
        let known = self.keeping.account.or(kept);
        known.or_else(|| self.account().account.user_id())
    }

    fn account(&self) -> SavedAccount {
        SavedAccount {
            account: Account {
                kind: self.session.kind(),
                token: self.token.clone(),
            },
            name: self.name.clone(),
            picture: self.picture.clone(),
        }
    }

    fn set_aside(mut self) -> Parked {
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
                place,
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
        let first = !std::mem::replace(&mut self.connected_once, true);
        let Some(kept) = self.kept.take() else {
            match arrival.filter(|_| first) {
                Some(Arrival::At(place)) => self.return_to(place),
                Some(Arrival::LatestConversation) => self.await_conversations(),
                Some(Arrival::Asking) => self.open_switcher(Errand::Visit, ""),
                None => {}
            }
            return;
        };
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
        let parked = self.parked.iter().enumerate();
        current
            .into_iter()
            .chain(parked.map(|(index, other)| (Some(index), other.saved.clone())))
            .map(|(parked, saved)| self.recognise(parked, saved))
            .collect()
    }

    fn recognise(&self, parked: Option<usize>, saved: SavedAccount) -> KnownAccount {
        let SavedAccount {
            account,
            mut name,
            mut picture,
        } = saved;
        let me = || Some(self.client()?.session.cache().me()?.id);
        let id = account
            .user_id()
            .or_else(|| parked.is_none().then(me).flatten());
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
            Some(index) if index < self.parked.len() => {
                let gone = self.parked.remove(index);
                self.forget_account(gone.user_id());
                self.save_accounts();
            }
            Some(_) => {}
        }
    }

    fn forget_account(&mut self, account: Option<UserId>) {
        if let Some(account) = account {
            self.forget_unsent(account);
            self.last_places.forget(account);
            self.change_settings(|settings| {
                settings.chosen_landings.remove(&account);
            });
        }
    }

    pub(super) fn has_other_accounts(&self) -> bool {
        self.behind.is_some() || !self.parked.is_empty()
    }

    pub(super) fn save_accounts(&self) {
        if !self.backend.keychain || !self.keychain_writable {
            return;
        }
        let waiting = self.awaiting_properties.iter().flatten();
        let accounts = self
            .everyone()
            .map(ClientScreen::account)
            .chain(waiting.map(|pending| pending.account.saved.clone()))
            .chain(self.parked.iter().map(|other| other.saved.clone()));
        keychain::save(accounts.collect());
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
        current.map(|client| client.set_aside())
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
            notify::post(alert);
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
            ConnectionState::Failed { .. } if !client.connected_once => {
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
        } else if let Some(next) = self.parked.pop() {
            self.start_session(next, false);
        }
    }

    pub fn switch_account(&mut self, index: usize) {
        if index >= self.parked.len() {
            return;
        }
        let next = self.parked.remove(index);
        if let Some(current) = self.set_current_aside() {
            self.parked.insert(index, current);
        }
        self.start_session(next, false);
        self.save_accounts();
    }

    pub fn logout(&mut self) {
        if self.call_here().is_some() {
            self.leave_voice();
        }
        self.discard_recording();
        self.forget_account(self.client().and_then(ClientScreen::user_id));
        self.screen = Screen::Starting;
        match self.parked.pop() {
            Some(next) => self.start_session(next, false),
            None => self.show_login(None),
        }
        self.save_accounts();
    }
}
