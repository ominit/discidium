use std::collections::{BTreeMap, BTreeSet};

use discidium_core::model::gateway::Event;
use discidium_core::model::{ChannelId, GuildId};
use discidium_core::{Account, ClientEvent, ConnectionState, SessionId};

use super::{ClientScreen, Screen, State, Unsent};
use crate::snapshot::Place;
use crate::{keychain, notify};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedAccount {
    pub account: Account,
    pub name: Option<String>,
}

pub(super) struct Kept {
    place: Place,
    channel: Option<ChannelId>,
    last_channels: BTreeMap<GuildId, ChannelId>,
    open_folders: BTreeSet<i64>,
    drafts: BTreeMap<ChannelId, Unsent>,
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

impl ClientScreen {
    fn saved(&self) -> SavedAccount {
        SavedAccount {
            account: Account {
                kind: self.session.kind(),
                token: self.token.clone(),
            },
            name: self.name.clone(),
        }
    }

    fn set_aside(mut self) -> Parked {
        let (place, channel) = (self.place, self.channel);
        self.leave_channel();
        Parked {
            saved: self.saved(),
            kept: Some(Kept {
                place,
                channel,
                last_channels: self.last_channels,
                open_folders: self.open_folders,
                drafts: self.drafts,
            }),
        }
    }

    pub(super) fn pick_up(&mut self) {
        let Some(kept) = self.kept.take() else {
            return;
        };
        self.last_channels = kept.last_channels;
        self.open_folders = kept.open_folders;
        self.drafts = kept.drafts;
        self.place = kept.place;
        let cache = self.session.cache();
        let channel = kept
            .channel
            .filter(|channel| cache.channel(*channel).is_some());
        drop(cache);
        match channel {
            Some(channel) => self.open(channel),
            None => self.refresh(),
        }
    }

    pub(super) fn learn_name(&mut self) -> bool {
        let name = self
            .session
            .cache()
            .me()
            .map(|me| me.display_name().to_owned());
        let changed = name.is_some() && name != self.name;
        if changed {
            self.name = name;
        }
        changed
    }
}

impl State {
    pub(super) fn everyone(&self) -> impl Iterator<Item = &ClientScreen> {
        self.client().into_iter().chain(self.behind.as_deref())
    }

    pub fn other_accounts(&self) -> impl Iterator<Item = Option<String>> {
        self.parked.iter().map(|other| {
            other.saved.name.clone().or_else(|| {
                let id = other.saved.account.user_id()?;
                let cache = self.client()?.session.cache();
                cache.user(id).map(|user| user.display_name().to_owned())
            })
        })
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
            .map(ClientScreen::saved)
            .chain(waiting.map(|pending| pending.account.saved.clone()))
            .chain(self.parked.iter().map(|other| other.saved.clone()));
        keychain::save(accounts.collect());
    }

    pub(super) fn set_current_aside(&mut self) -> Option<Parked> {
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
            && let Some(alert) = notify::alert_for(&client.session.cache(), message)
        {
            notify::post(alert);
        }
        let ClientEvent::Connection(connection) = event else {
            return;
        };
        client.connection = connection.clone();
        match connection {
            ConnectionState::Connected => {
                client.connected_once = true;
                client.pick_up();
                client.load_open_channel();
                if client.learn_name() || std::mem::take(&mut client.save_on_connect) {
                    self.save_accounts();
                }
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
            current.status_menu = false;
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
        self.screen = Screen::Starting;
        match self.parked.pop() {
            Some(next) => self.start_session(next, false),
            None => self.show_login(None),
        }
        self.save_accounts();
    }
}
