use discidium_core::model::{GuildEmoji, GuildId, MessageId, ReactionEmoji, StickerItem};
use discidium_core::{Cache, GuildInfo};
use rune::TextEdit;

use crate::gifs::Gifs;

pub mod names;

pub const COLUMNS: usize = 9;
const NEWEST_UNICODE: u32 = 17;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Compose,
    React(MessageId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Gifs,
    Stickers,
    Emoji,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub name: String,
    pub tag: String,
    pub image: Option<String>,
    pub emoji: ReactionEmoji,
    pub locked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Heading(String),
    Choices(Vec<Choice>),
}

pub struct Panel {
    pub purpose: Purpose,
    pub tab: Tab,
    pub gifs: Gifs,
    pub stickers: Vec<StickerItem>,
    pub query: TextEdit,
    pub rows: Vec<Row>,
    guild: Option<GuildId>,
    searched: Option<String>,
}

impl Panel {
    pub fn new(purpose: Purpose, tab: Tab, guild: Option<GuildId>, cache: &Cache) -> Self {
        let mut query = TextEdit::new("");
        query.focused = true;
        let mut panel = Self {
            purpose,
            tab,
            gifs: Gifs::default(),
            stickers: Vec::new(),
            query,
            rows: Vec::new(),
            guild,
            searched: None,
        };
        panel.refresh(cache);
        panel
    }

    pub fn refresh(&mut self, cache: &Cache) -> bool {
        if self.searched.as_deref() == Some(self.query.text.as_str()) {
            return false;
        }
        match self.tab {
            Tab::Emoji => self.rows = rows(cache, self.guild, &self.query.text),
            Tab::Stickers => self.stickers = stickers(cache, self.guild, &self.query.text),
            Tab::Gifs => {}
        }
        self.searched = Some(self.query.text.clone());
        true
    }

    pub fn switch(&mut self, tab: Tab) {
        self.tab = tab;
        self.query.clear();
        self.query.focused = true;
        self.searched = None;
    }

    pub fn first(&self) -> Option<&Choice> {
        self.rows.iter().find_map(|row| match row {
            Row::Choices(choices) => choices.iter().find(|choice| !choice.locked),
            Row::Heading(_) => None,
        })
    }

    pub fn choice(&self, tag: &str) -> Option<&Choice> {
        self.rows
            .iter()
            .filter_map(|row| match row {
                Row::Choices(choices) => Some(choices),
                Row::Heading(_) => None,
            })
            .flatten()
            .find(|choice| choice.tag == tag)
    }
}

pub fn standard(emoji: &'static emojis::Emoji) -> Choice {
    Choice {
        name: names::of(emoji.as_str())
            .first()
            .map_or_else(|| emoji.name().replace(' ', "_"), |name| (*name).to_owned()),
        tag: emoji.as_str().to_owned(),
        image: None,
        emoji: ReactionEmoji {
            id: None,
            name: Some(emoji.as_str().to_owned()),
            animated: false,
        },
        locked: false,
    }
}

pub fn all_standard() -> impl Iterator<Item = &'static emojis::Emoji> {
    emojis::iter().filter(|emoji| is_common(emoji))
}

fn is_common(emoji: &emojis::Emoji) -> bool {
    emoji.unicode_version().major() <= NEWEST_UNICODE
}

pub fn matches(emoji: &emojis::Emoji, query: &str) -> Option<u8> {
    let spoken = emoji.name().replace(' ', "_");
    let names = || {
        names::of(emoji.as_str())
            .iter()
            .copied()
            .chain(std::iter::once(spoken.as_str()))
    };
    if names().any(|name| name == query) {
        Some(0)
    } else if names().any(|name| name.starts_with(query)) {
        Some(1)
    } else if names().any(|name| name.contains(query)) {
        Some(2)
    } else {
        None
    }
}

pub fn can_use_everywhere(cache: &Cache) -> bool {
    cache
        .me()
        .is_some_and(|me| me.bot || me.premium_type.is_some_and(|kind| kind > 0))
}

pub fn usable(
    cache: &Cache,
    here: Option<GuildId>,
) -> impl Iterator<Item = (&GuildInfo, &GuildEmoji)> {
    let everywhere = can_use_everywhere(cache);
    let mut guilds: Vec<&GuildInfo> = cache
        .guilds()
        .filter(|guild| everywhere || Some(guild.id) == here)
        .collect();
    guilds.sort_by_key(|guild| Some(guild.id) != here);
    guilds
        .into_iter()
        .flat_map(|guild| guild.emojis.iter().map(move |emoji| (guild, emoji)))
        .filter(move |(_, emoji)| emoji.available && (everywhere || !emoji.animated))
}

fn stickers(cache: &Cache, here: Option<GuildId>, query: &str) -> Vec<StickerItem> {
    let query = query.trim().to_lowercase();
    let everywhere = can_use_everywhere(cache);
    let mut guilds: Vec<_> = cache
        .guilds()
        .filter(|guild| everywhere || Some(guild.id) == here)
        .collect();
    guilds.sort_by_key(|guild| Some(guild.id) != here);
    guilds
        .into_iter()
        .flat_map(|guild| &guild.stickers)
        .filter(|sticker| {
            sticker.available
                && sticker.item.image_url().is_some()
                && (sticker.item.name.to_lowercase().contains(&query)
                    || sticker.tags.to_lowercase().contains(&query))
        })
        .map(|sticker| sticker.item.clone())
        .collect()
}

fn rows(cache: &Cache, here: Option<GuildId>, query: &str) -> Vec<Row> {
    let query = query
        .trim()
        .trim_matches(':')
        .to_lowercase()
        .replace(' ', "_");
    let everywhere = can_use_everywhere(cache);
    let mut guilds: Vec<_> = cache.guilds().collect();
    guilds.sort_by_key(|guild| Some(guild.id) != here);
    let custom = guilds.into_iter().map(|guild| {
        let choices: Vec<Choice> = guild
            .emojis
            .iter()
            .filter(|emoji| emoji.available && emoji.name.to_lowercase().contains(&query))
            .map(|emoji| Choice {
                name: emoji.name.clone(),
                tag: emoji.tag(),
                image: Some(crate::markdown::Emoji::url_for(
                    emoji.id.get(),
                    emoji.animated,
                )),
                emoji: ReactionEmoji {
                    id: Some(emoji.id.cast()),
                    name: Some(emoji.name.clone()),
                    animated: emoji.animated,
                },
                locked: !everywhere && (emoji.animated || Some(guild.id) != here),
            })
            .collect();
        (guild.name.clone().unwrap_or_default(), choices)
    });
    let standard: Vec<(String, Vec<Choice>)> = if query.is_empty() {
        emojis::Group::iter()
            .map(|group| {
                (
                    group_name(group).to_owned(),
                    group
                        .emojis()
                        .filter(|emoji| is_common(emoji))
                        .map(standard)
                        .collect(),
                )
            })
            .collect()
    } else {
        let mut found: Vec<(u8, &'static emojis::Emoji)> = all_standard()
            .filter_map(|emoji| Some((matches(emoji, &query)?, emoji)))
            .collect();
        found.sort_by_key(|(rank, _)| *rank);
        let choices = found
            .into_iter()
            .map(|(_, emoji)| standard(emoji))
            .collect();
        vec![("Emoji".to_owned(), choices)]
    };
    let mut rows = Vec::new();
    for (title, choices) in custom.chain(standard) {
        if !choices.is_empty() {
            rows.push(Row::Heading(title));
            rows.extend(
                choices
                    .chunks(COLUMNS)
                    .map(|chunk| Row::Choices(chunk.to_vec())),
            );
        }
    }
    rows
}

const fn group_name(group: emojis::Group) -> &'static str {
    match group {
        emojis::Group::SmileysAndEmotion => "Smileys",
        emojis::Group::PeopleAndBody => "People",
        emojis::Group::AnimalsAndNature => "Nature",
        emojis::Group::FoodAndDrink => "Food",
        emojis::Group::TravelAndPlaces => "Travel",
        emojis::Group::Activities => "Activities",
        emojis::Group::Objects => "Objects",
        emojis::Group::Symbols => "Symbols",
        emojis::Group::Flags => "Flags",
    }
}

#[cfg(test)]
mod tests;
