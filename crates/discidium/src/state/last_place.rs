use std::collections::BTreeMap;

use discidium_core::model::UserId;

use super::*;
use crate::settings::{Address, Landing};

const RETURN_WITHIN: Duration = Duration::from_secs(10);

#[derive(Clone, Copy)]
pub(super) enum Arrival {
    At(Address),
    LatestConversation,
    Asking,
}

#[derive(Clone, Copy)]
pub(super) struct Returning {
    to: Option<Address>,
    until: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Seen {
    last: Address,
    server: Option<Address>,
}

const fn address(channel: &discidium_core::model::Channel) -> Address {
    Address {
        guild: channel.guild_id,
        channel: Some(channel.id),
    }
}

type Places = BTreeMap<UserId, Seen>;

pub(super) struct Saved {
    file: Option<PathBuf>,
    known: Places,
    written: Places,
}

impl Saved {
    pub fn load(file: Option<PathBuf>) -> Self {
        let known: Places = file
            .as_ref()
            .and_then(|file| std::fs::read(file).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            file,
            written: known.clone(),
            known,
        }
    }

    fn note(&mut self, account: UserId, last: Address) {
        let before = self.known.get(&account).and_then(|seen| seen.server);
        let server = last.guild.map(|_| last).or(before);
        self.known.insert(account, Seen { last, server });
    }

    fn save(&mut self) {
        if self.known == self.written {
            return;
        }
        self.written.clone_from(&self.known);
        let Some(file) = &self.file else {
            return;
        };
        let written = serde_json::to_vec(&self.known)
            .map_err(std::io::Error::other)
            .and_then(|known| crate::private_file::write(file, known));
        if let Err(error) = written {
            warn!(%error, "could not remember the open channel");
        }
    }

    pub fn forget(&mut self, account: UserId) {
        self.known.remove(&account);
        if self.written.contains_key(&account) {
            self.save();
        }
    }
}

impl ClientScreen {
    pub(super) fn last_place(&self) -> Address {
        if let Some(to) = self.returning.and_then(|returning| returning.to) {
            return to;
        }
        Address {
            guild: match self.place {
                Place::Home => None,
                Place::Guild(guild) => Some(guild),
            },
            channel: self.channel,
        }
    }

    pub(super) fn keep_landing(&mut self) {
        if self.source == AccountSource::Provisional {
            self.source = AccountSource::Saved;
        }
    }

    pub(super) fn reconcile_landing(&mut self, arrival: Option<Arrival>) {
        if self.settings.is_some()
            || self.profile.is_some()
            || self.panel.is_some()
            || self
                .switcher
                .as_ref()
                .is_some_and(|switcher| !switcher.query.text.is_empty())
        {
            return;
        }
        self.returning = None;
        match arrival {
            Some(Arrival::At(to)) => {
                self.switcher = None;
                if to == self.last_place()
                    && let Some(channel) = self.channel
                    && self.can_reopen(channel)
                {
                    self.pick_reading_place(channel);
                } else {
                    self.return_to(to);
                }
            }
            Some(Arrival::LatestConversation) => self.await_conversations(),
            Some(Arrival::Asking) if self.switcher.is_none() => {
                self.open_switcher(Errand::Visit, "")
            }
            None if self.channel.is_some() => {
                self.leave_channel();
                self.place = Place::Home;
                self.refresh();
            }
            _ => {}
        }
    }

    pub(super) fn return_to(&mut self, to: Address) {
        self.go_back(Some(to));
        self.keep_returning();
    }

    pub(super) fn await_conversations(&mut self) {
        self.go_back(None);
    }

    fn go_back(&mut self, to: Option<Address>) {
        self.returning = Some(Returning {
            to,
            until: Instant::now() + RETURN_WITHIN,
        });
    }

    pub(super) fn conversations_restored(&mut self) {
        if !self.waiting_for_latest_dm() {
            return;
        }
        self.returning = None;
        let latest = self
            .session
            .cache()
            .private_channels()
            .first()
            .copied()
            .map(address);
        if let Some(latest) = latest {
            self.return_to(latest);
        }
    }

    pub(super) fn waiting_for_latest_dm(&self) -> bool {
        self.returning.is_some_and(|pending| pending.to.is_none())
    }

    fn can_reopen(&self, id: ChannelId) -> bool {
        let cache = self.session.cache();
        cache
            .channel(id)
            .is_some_and(|channel| channel.kind.is_private() || cache.can_view(channel))
    }

    pub(super) fn keep_returning(&mut self) -> bool {
        let Some(Returning { to, until }) = self.returning else {
            return false;
        };
        let Some(to) = to else {
            self.returning.take_if(|_| until <= Instant::now());
            return false;
        };
        let channel = to.channel.filter(|id| self.can_reopen(*id));
        let cache = self.session.cache();
        let ready = match to.guild {
            Some(guild) => cache.guild(guild).is_some_and(|guild| !guild.unavailable),
            None => channel == to.channel,
        };
        drop(cache);
        if !ready {
            self.returning.take_if(|_| until <= Instant::now());
            return false;
        }
        self.returning = None;
        self.place = to.guild.map_or(Place::Home, Place::Guild);
        if let Some(next) = channel.or_else(|| self.entrance(to.guild?)) {
            self.show(next);
        } else {
            self.leave_channel();
            self.refresh();
        }
        true
    }
}

impl State {
    pub(super) fn arrival(&self, session: SessionId) -> Option<Arrival> {
        let mut clients = self.everyone();
        let client = clients.find(|client| client.session.id() == session)?;
        let cache = client.session.cache();
        let me = cache.me()?.id;
        let bot = client.session.kind() == AccountKind::Bot;
        let mention = cache.newest_mention().map(address);
        let latest = cache.private_channels().first().copied().map(address);
        drop(cache);
        if let Some(mention) = mention.filter(|_| self.settings.mentions_first) {
            return Some(Arrival::At(mention));
        }
        let places = self.stores.last_places.borrow();
        let seen = places.known.get(&me);
        let place = match self.settings.landing {
            Landing::Friends => None,
            Landing::LatestConversation if bot => return Some(Arrival::LatestConversation),
            Landing::LatestConversation => latest,
            Landing::LastPlace => seen.map(|seen| seen.last),
            Landing::LastServer => seen.and_then(|seen| seen.server),
            Landing::Chosen => self.settings.chosen_landings.get(&me).copied(),
            Landing::Ask => return Some(Arrival::Asking),
        };
        place.map(Arrival::At)
    }

    pub(super) fn land_on(&mut self, channel: ChannelId) {
        let Some(client) = self.client() else {
            return;
        };
        let cache = client.session.cache();
        let (Some(me), Some(channel)) = (cache.me(), cache.channel(channel)) else {
            return;
        };
        let (me, guild, channel) = (me.id, channel.guild_id, Some(channel.id));
        drop(cache);
        self.change_settings(|settings| {
            settings.landing = Landing::Chosen;
            let place = Address { guild, channel };
            settings.chosen_landings.insert(me, place);
        });
    }

    pub(super) fn remember_places(&mut self) {
        let clients = self
            .everyone()
            .filter(|client| matches!(client.source, AccountSource::Saved | AccountSource::Live));
        let places = clients.filter_map(|client| {
            let me = client.session.cache().me()?.id;
            Some((me, client.last_place()))
        });
        let places: Vec<_> = places.collect();
        for (account, place) in places {
            self.stores.last_places.borrow_mut().note(account, place);
        }
        if matches!(
            self.settings.landing,
            Landing::LastPlace | Landing::LastServer
        ) {
            self.stores.last_places.borrow_mut().save();
        }
    }
}
