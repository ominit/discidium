use discidium_core::Cache;
use discidium_core::model::{ChannelId, ChannelKind};
use rune::TextEdit;

const LIMIT: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub channel: ChannelId,
    pub label: String,
    pub place: String,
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
    let direct = cache.private_channels().into_iter().map(|channel| Hit {
        channel: channel.id,
        label: cache.channel_label(channel),
        place: "Direct message".to_owned(),
    });
    let in_guilds = cache.guilds().flat_map(|guild| {
        let place = guild.name.clone().unwrap_or_default();
        cache
            .channel_entries(guild.id)
            .into_iter()
            .filter(|entry| {
                entry.channel.kind != ChannelKind::Category && entry.channel.kind.has_text()
            })
            .map(move |entry| Hit {
                channel: entry.channel.id,
                label: cache.channel_label(entry.channel),
                place: place.clone(),
            })
    });
    let mut ranked: Vec<(u8, Hit)> = direct
        .chain(in_guilds)
        .filter_map(|hit| {
            let label = hit.label.to_lowercase();
            let rank = if query.is_empty() || label.starts_with(&query) {
                0
            } else if label.contains(&query) {
                1
            } else {
                return None;
            };
            Some((rank, hit))
        })
        .collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.into_iter().take(LIMIT).map(|(_, hit)| hit).collect()
}

#[cfg(test)]
mod tests;
