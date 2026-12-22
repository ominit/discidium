use discidium_core::Cache;
use discidium_core::model::{Channel, ChannelId};
use rune::TextEdit;

use crate::snapshot::{ChannelLook, channel_look};

const LIMIT: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub channel: ChannelId,
    pub label: String,
    pub place: String,
    pub look: ChannelLook,
    pub seed: u64,
    pub avatar: Option<String>,
}

pub struct Switcher {
    pub query: TextEdit,
    pub selected: usize,
    pub hits: Vec<Hit>,
    searched: Option<String>,
}

impl Switcher {
    pub fn new() -> Self {
        let mut query = TextEdit::new("");
        query.focused = true;
        Self {
            query,
            selected: 0,
            hits: Vec::new(),
            searched: None,
        }
    }

    pub fn refresh(&mut self, cache: &Cache) -> bool {
        if self.searched.as_deref() == Some(self.query.text.as_str()) {
            return false;
        }
        self.hits = search(cache, &self.query.text);
        self.selected = 0;
        self.searched = Some(self.query.text.clone());
        true
    }

    pub fn step(&mut self, down: bool) {
        let last = self.hits.len().saturating_sub(1);
        self.selected = if down {
            (self.selected + 1).min(last)
        } else {
            self.selected.saturating_sub(1)
        };
    }

    pub fn chosen(&self) -> Option<ChannelId> {
        self.hits.get(self.selected).map(|hit| hit.channel)
    }
}

pub fn search(cache: &Cache, query: &str) -> Vec<Hit> {
    let query = query.trim().to_lowercase();
    let rank = |label: &str| {
        let label = label.to_lowercase();
        if label.starts_with(&query) {
            Some(0)
        } else if label.contains(&query) {
            Some(1)
        } else {
            None
        }
    };
    let mut ranked: Vec<(u8, usize, u32, Hit)> = cache
        .private_channels()
        .into_iter()
        .enumerate()
        .filter_map(|(order, channel)| {
            let label = cache.channel_label(channel);
            let recipients = cache.recipients(channel);
            let only = match recipients.as_slice() {
                [only] => Some(*only),
                _ => None,
            };
            let hit = Hit {
                channel: channel.id,
                place: "Direct messages".to_owned(),
                label,
                look: channel_look(channel),
                seed: only.map_or(channel.id.get(), |user| user.id.get()),
                avatar: only.and_then(|user| user.avatar_url(96)),
            };
            Some((
                rank(&hit.label)?,
                0,
                u32::try_from(order).unwrap_or(u32::MAX),
                hit,
            ))
        })
        .collect();
    for (order, guild) in cache.guilds().enumerate() {
        let named = |channel: &Channel| {
            channel
                .name
                .as_deref()
                .is_some_and(|name| rank(name).is_some())
        };
        let found = cache.find_channels(guild, named).filter_map(|channel| {
            let label = cache.channel_label(channel);
            let hit = Hit {
                channel: channel.id,
                place: guild.name.clone().unwrap_or_default(),
                label,
                look: channel_look(channel),
                seed: channel.id.get(),
                avatar: None,
            };
            let position = u32::try_from(channel.position.unwrap_or_default()).unwrap_or_default();
            Some((rank(&hit.label)?, order + 1, position, hit))
        });
        ranked.extend(found);
    }
    ranked.sort_by_key(|(rank, place, position, _)| (*rank, *place, *position));
    ranked
        .into_iter()
        .take(LIMIT)
        .map(|(_, _, _, hit)| hit)
        .collect()
}

#[cfg(test)]
mod tests;
