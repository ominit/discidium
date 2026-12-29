use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use discidium_core::model::{Channel, ChannelId, MessageId, UserId};
use discidium_core::{Cache, PeopleSearch, Session};
use rune::TextEdit;

use crate::snapshot::{ChannelLook, channel_look};

const LIMIT: usize = 8;
const MOST_LISTED: usize = 100;
const MOST_PEOPLE: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Channel(ChannelId),
    Person(UserId),
}

impl Target {
    pub fn key(self) -> String {
        match self {
            Self::Channel(channel) => format!("switch-{channel}"),
            Self::Person(user) => format!("switch-person-{user}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub target: Target,
    pub label: String,
    pub place: String,
    pub look: ChannelLook,
    pub seed: u64,
    pub avatar: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Everything,
    ExistingConversations,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Errand {
    Visit,
    Forward(ChannelId, MessageId),
    Landing,
}

impl Errand {
    const fn scope(self) -> Scope {
        match self {
            Self::Visit => Scope::Everything,
            Self::Forward(..) | Self::Landing => Scope::ExistingConversations,
        }
    }
}

pub struct Switcher {
    pub query: TextEdit,
    pub selected: usize,
    pub hits: Vec<Hit>,
    pub errand: Errand,
    searched: Option<(String, usize, usize)>,
    asked: Option<String>,
    search: Option<PeopleSearch>,
}

impl Switcher {
    pub fn new(errand: Errand, typed: &str) -> Self {
        let mut query = TextEdit::new(typed);
        query.set_caret(typed.len());
        query.focused = true;
        Self {
            query,
            selected: 0,
            hits: Vec::new(),
            errand,
            searched: None,
            asked: None,
            search: None,
        }
    }

    pub fn refresh(&mut self, cache: &Cache) -> bool {
        let now = (
            self.query.text.clone(),
            cache.known_members(),
            cache.known_channels(),
        );
        if self.searched.as_ref() == Some(&now) {
            return false;
        }
        let same_query = self
            .searched
            .as_ref()
            .is_some_and(|(query, ..)| *query == now.0);
        let chosen = self.chosen().filter(|_| same_query);
        self.hits = search(cache, &now.0, self.errand.scope());
        self.selected = chosen
            .and_then(|chosen| self.hits.iter().position(|hit| hit.target == chosen))
            .unwrap_or_default();
        self.searched = Some(now);
        true
    }

    pub fn look_up(&mut self, session: &Session) {
        let name = name_in(&self.query.text);
        if self.errand != Errand::Visit || self.asked.as_deref() == Some(name) {
            return;
        }
        self.search = session.find_people(name);
        self.asked = Some(name.to_owned());
    }

    pub fn step(&mut self, down: bool) {
        let last = self.hits.len().saturating_sub(1);
        self.selected = if down {
            (self.selected + 1).min(last)
        } else {
            self.selected.saturating_sub(1)
        };
    }

    pub fn chosen(&self) -> Option<Target> {
        self.hits.get(self.selected).map(|hit| hit.target)
    }
}

fn name_in(query: &str) -> &str {
    let query = query.trim();
    query.strip_prefix('@').unwrap_or(query)
}

fn rank(names: &[&str], query: &str) -> Option<u8> {
    names
        .iter()
        .filter_map(|name| {
            let name = if name
                .bytes()
                .all(|byte| byte.is_ascii() && !byte.is_ascii_uppercase())
            {
                Cow::Borrowed(*name)
            } else {
                Cow::Owned(name.to_lowercase())
            };
            if name == query {
                Some(0)
            } else if name.starts_with(query) {
                Some(1)
            } else if name.contains(query) {
                Some(2)
            } else {
                None
            }
        })
        .min()
}

type Ranked = (u8, usize, u32, Hit);

fn conversations(cache: &Cache, private: &[&Channel], query: &str) -> Vec<Ranked> {
    private
        .iter()
        .copied()
        .enumerate()
        .filter_map(|(order, channel)| {
            let label = cache.channel_label(channel);
            let recipients = cache.recipients(channel);
            let only = match recipients.as_slice() {
                [only] => Some(*only),
                _ => None,
            };
            let username = only.map_or("", |user| user.username.as_str());
            let rank = rank(&[&label, username], query)?;
            let hit = Hit {
                target: Target::Channel(channel.id),
                place: "Direct messages".to_owned(),
                label,
                look: channel_look(channel),
                seed: only.map_or(channel.id.get(), |user| user.id.get()),
                avatar: only.and_then(|user| user.avatar_url(96)),
            };
            Some((rank, 0, u32::try_from(order).unwrap_or(u32::MAX), hit))
        })
        .collect()
}

fn people(cache: &Cache, private: &[&Channel], query: &str, most: usize) -> Vec<Ranked> {
    let talking: BTreeSet<UserId> = private
        .iter()
        .copied()
        .filter_map(|channel| match cache.recipients(channel).as_slice() {
            [only] => Some(only.id),
            _ => None,
        })
        .collect();
    let mut found = BTreeMap::new();
    for (user, nick) in cache.people() {
        if talking.contains(&user.id) {
            continue;
        }
        let names = [
            user.display_name(),
            &user.username,
            nick.unwrap_or_default(),
        ];
        if let Some(rank) = rank(&names, query) {
            let best = found.entry(user.id).or_insert((rank, user));
            best.0 = best.0.min(rank);
        }
    }
    let mut found: Vec<_> = found.into_values().collect();
    found.sort_by_cached_key(|(rank, user)| (*rank, user.display_name().to_lowercase()));
    found
        .into_iter()
        .take(most)
        .zip(0..)
        .map(|((rank, user), order)| {
            let hit = Hit {
                target: Target::Person(user.id),
                place: user.username.clone(),
                label: user.display_name().to_owned(),
                look: ChannelLook::Person,
                seed: user.id.get(),
                avatar: user.avatar_url(96),
            };
            (rank, usize::MAX, order, hit)
        })
        .collect()
}

fn channels(cache: &Cache, query: &str) -> Vec<Ranked> {
    let mut ranked = Vec::new();
    for (order, guild) in cache.guilds().enumerate() {
        let named = |channel: &Channel| {
            channel
                .name
                .as_deref()
                .is_some_and(|name| rank(&[name], query).is_some())
        };
        let found = cache.find_channels(guild, named).filter_map(|channel| {
            let label = cache.channel_label(channel);
            let rank = rank(&[&label], query)?;
            let hit = Hit {
                target: Target::Channel(channel.id),
                place: guild.name.clone().unwrap_or_default(),
                label,
                look: channel_look(channel),
                seed: channel.id.get(),
                avatar: None,
            };
            let position = u32::try_from(channel.position.unwrap_or_default()).unwrap_or_default();
            Some((rank, order + 1, position, hit))
        });
        ranked.extend(found);
    }
    ranked
}

fn sort(ranked: &mut [Ranked]) {
    ranked.sort_by_key(|(rank, place, position, _)| (*rank, *place, *position));
}

pub fn search(cache: &Cache, query: &str, scope: Scope) -> Vec<Hit> {
    let only_people = query.trim().starts_with('@');
    let query = name_in(query).to_lowercase();
    let limit = if only_people { MOST_LISTED } else { LIMIT };
    let private = cache.private_channels();
    let mut ranked = conversations(cache, &private, &query);
    if !only_people && (!query.is_empty() || ranked.len() < limit) {
        ranked.extend(channels(cache, &query));
    }
    let people = match scope {
        Scope::Everything if only_people => people(cache, &private, &query, limit),
        Scope::Everything if !query.is_empty() => people(cache, &private, &query, MOST_PEOPLE),
        Scope::Everything | Scope::ExistingConversations => Vec::new(),
    };
    sort(&mut ranked);
    ranked.truncate(limit.saturating_sub(people.len()));
    ranked.extend(people);
    sort(&mut ranked);
    ranked.into_iter().map(|(_, _, _, hit)| hit).collect()
}

#[cfg(test)]
mod tests;
