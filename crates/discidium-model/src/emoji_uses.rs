use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use prost::Message as _;
use serde::{Deserialize, Serialize};

const REMEMBERED: usize = 10;
const SHOWN: usize = 42;
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UsedIn {
    Message,
    Reaction,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmojiUse {
    pub key: String,
    pub used_in: UsedIn,
    pub at_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Uses {
    total: u32,
    recent: Vec<u64>,
}

type Table = Vec<(String, Uses)>;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmojiUses {
    #[serde(default)]
    messages: Table,
    #[serde(default)]
    reactions: Table,
}

const fn weight(age_days: u64) -> u64 {
    match age_days {
        0..=3 => 100,
        4..=15 => 70,
        16..=30 => 50,
        31..=45 => 30,
        46..=80 => 10,
        _ => 1,
    }
}

impl Uses {
    fn track(&mut self, at_ms: u64) {
        self.total = self.total.saturating_add(1);
        self.recent.push(at_ms);
        self.recent.sort_unstable();
        let extra = self.recent.len().saturating_sub(REMEMBERED);
        self.recent.drain(..extra);
    }

    fn score(&self, now_ms: u64) -> u64 {
        self.recent
            .iter()
            .take(REMEMBERED)
            .map(|at| weight(now_ms.saturating_sub(*at) / DAY_MS))
            .sum()
    }

    fn in_messages(&self, now_ms: u64) -> u64 {
        let counted = u64::try_from(self.recent.len().min(REMEMBERED)).unwrap_or(u64::MAX);
        if counted == 0 {
            return 0;
        }
        (u64::from(self.total) * self.score(now_ms)).div_ceil(counted)
    }

    fn in_reactions(&self, now_ms: u64, most: u64) -> u64 {
        if self.recent.is_empty() || most == 0 {
            return 0;
        }
        (1000 * u64::from(self.total) + 4 * self.score(now_ms) * most) / (5 * most)
    }
}

fn ranked(table: &Table, rank: impl Fn(&Uses) -> u64) -> Vec<&str> {
    let mut keys: Vec<(u64, &str)> = table
        .iter()
        .map(|(key, uses)| (rank(uses), key.as_str()))
        .filter(|(rank, _)| *rank > 0)
        .collect();
    keys.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
    keys.into_iter().take(SHOWN).map(|(_, key)| key).collect()
}

impl EmojiUses {
    pub fn read(&self, encoded: &str, partial: bool) -> Option<(Self, Option<u32>)> {
        let bytes = STANDARD.decode(encoded.trim()).ok()?;
        let settings = proto::Frecency::decode(bytes.as_slice()).ok()?;
        let table = |stored: Option<proto::Table>, known: &Table| match stored {
            Some(stored) => stored.into(),
            None if partial => known.clone(),
            None => Table::new(),
        };
        let uses = Self {
            messages: table(settings.messages, &self.messages),
            reactions: table(settings.reactions, &self.reactions),
        };
        Some((uses, settings.versions.map(|versions| versions.data)))
    }

    pub fn to_proto(&self, changed: &[EmojiUse], now_ms: u64) -> String {
        let has = |used_in| changed.iter().any(|used| used.used_in == used_in);
        let most = self.most_reactions();
        let settings = proto::Frecency {
            versions: None,
            messages: has(UsedIn::Message).then(|| {
                proto::Table::new(&self.messages, now_ms, |uses| uses.in_messages(now_ms))
            }),
            reactions: has(UsedIn::Reaction).then(|| {
                proto::Table::new(&self.reactions, now_ms, |uses| {
                    uses.in_reactions(now_ms, most)
                })
            }),
        };
        STANDARD.encode(settings.encode_to_vec())
    }

    pub fn track(&mut self, used: &EmojiUse) {
        let table = match used.used_in {
            UsedIn::Message => &mut self.messages,
            UsedIn::Reaction => &mut self.reactions,
        };
        if let Some((_, uses)) = table.iter_mut().find(|(key, _)| *key == used.key) {
            uses.track(used.at_ms);
            return;
        }
        let mut uses = Uses::default();
        uses.track(used.at_ms);
        table.push((used.key.clone(), uses));
    }

    pub fn frequent(&self, used_in: UsedIn, now_ms: u64) -> Vec<&str> {
        match used_in {
            UsedIn::Message => ranked(&self.messages, |uses| uses.in_messages(now_ms)),
            UsedIn::Reaction => {
                let most = self.most_reactions();
                ranked(&self.reactions, |uses| uses.in_reactions(now_ms, most))
            }
        }
    }

    fn most_reactions(&self) -> u64 {
        let totals = self.reactions.iter().map(|(_, uses)| uses.total);
        u64::from(totals.max().unwrap_or_default())
    }
}

impl From<proto::Table> for Table {
    fn from(table: proto::Table) -> Self {
        table
            .entries
            .into_iter()
            .map(|entry| {
                let item = entry.item.unwrap_or_default();
                let uses = Uses {
                    total: item.total_uses,
                    recent: item.recent_uses,
                };
                (entry.key, uses)
            })
            .collect()
    }
}

mod proto {
    use super::Uses;

    #[derive(Clone, PartialEq, Eq, prost::Message)]
    pub struct Frecency {
        #[prost(message, optional, tag = "1")]
        pub versions: Option<Versions>,
        #[prost(message, optional, tag = "6")]
        pub messages: Option<Table>,
        #[prost(message, optional, tag = "13")]
        pub reactions: Option<Table>,
    }

    #[derive(Clone, Copy, PartialEq, Eq, prost::Message)]
    pub struct Versions {
        #[prost(uint32, tag = "3")]
        pub data: u32,
    }

    #[derive(Clone, PartialEq, Eq, prost::Message)]
    pub struct Table {
        #[prost(message, repeated, tag = "1")]
        pub entries: Vec<Entry>,
    }

    #[derive(Clone, PartialEq, Eq, prost::Message)]
    pub struct Entry {
        #[prost(string, tag = "1")]
        pub key: String,
        #[prost(message, optional, tag = "2")]
        pub item: Option<Item>,
    }

    #[derive(Clone, PartialEq, Eq, prost::Message)]
    pub struct Item {
        #[prost(uint32, tag = "1")]
        pub total_uses: u32,
        #[prost(uint64, repeated, tag = "2")]
        pub recent_uses: Vec<u64>,
        #[prost(int32, tag = "3")]
        pub frecency: i32,
        #[prost(int32, tag = "4")]
        pub score: i32,
    }

    impl Table {
        pub(super) fn new(table: &super::Table, now_ms: u64, rank: impl Fn(&Uses) -> u64) -> Self {
            let clamp = |value: u64| i32::try_from(value).unwrap_or(i32::MAX);
            Self {
                entries: table
                    .iter()
                    .map(|(key, uses)| Entry {
                        key: key.clone(),
                        item: Some(Item {
                            total_uses: uses.total,
                            recent_uses: uses.recent.clone(),
                            frecency: clamp(rank(uses)),
                            score: clamp(uses.score(now_ms)),
                        }),
                    })
                    .collect(),
            }
        }
    }
}

#[cfg(test)]
mod tests;
