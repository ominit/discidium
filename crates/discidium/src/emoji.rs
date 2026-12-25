use std::collections::BTreeSet;

use discidium_core::model::{GuildEmoji, GuildId, MessageId, ReactionEmoji, StickerItem, UsedIn};
use discidium_core::{Cache, GuildInfo, RailEntry};
use emojis::{Group, SkinTone};
use rune::{Icon, TextEdit};
use serde::{Deserialize, Serialize};

use crate::gifs::Gifs;
use crate::icons;

pub mod grid;
pub mod keys;
pub mod names;
mod stickers;

use grid::{Face, Grid, Section};

const NEWEST_UNICODE: u32 = 17;
const FULL_NITRO: u8 = 2;
const BASIC_NITRO: u8 = 3;
pub const COLUMNS: usize = 9;
pub const STICKER_COLUMNS: usize = 4;
pub const EMOJI_CELL: f32 = 48.0;
pub const STICKER_CELL: f32 = 104.0;
pub const FREQUENT: &str = "frequent";

pub const TONES: [SkinTone; 6] = [
    SkinTone::Default,
    SkinTone::Light,
    SkinTone::MediumLight,
    SkinTone::Medium,
    SkinTone::MediumDark,
    SkinTone::Dark,
];

struct Category {
    id: &'static str,
    title: &'static str,
    icon: &'static Icon,
    groups: &'static [Group],
}

const CATEGORIES: [Category; 8] = [
    Category {
        id: "people",
        title: "People",
        icon: &icons::EMOJI,
        groups: &[Group::SmileysAndEmotion, Group::PeopleAndBody],
    },
    Category {
        id: "nature",
        title: "Nature",
        icon: &icons::LEAF,
        groups: &[Group::AnimalsAndNature],
    },
    Category {
        id: "food",
        title: "Food",
        icon: &icons::UTENSILS,
        groups: &[Group::FoodAndDrink],
    },
    Category {
        id: "activities",
        title: "Activities",
        icon: &icons::CONSOLE,
        groups: &[Group::Activities],
    },
    Category {
        id: "travel",
        title: "Travel",
        icon: &icons::CAR,
        groups: &[Group::TravelAndPlaces],
    },
    Category {
        id: "objects",
        title: "Objects",
        icon: &icons::LIGHTBULB,
        groups: &[Group::Objects],
    },
    Category {
        id: "symbols",
        title: "Symbols",
        icon: &icons::HEART,
        groups: &[Group::Symbols],
    },
    Category {
        id: "flags",
        title: "Flags",
        icon: &icons::FLAG,
        groups: &[Group::Flags],
    },
];

pub const FIRST_CATEGORY: &str = CATEGORIES[0].id;

pub fn is_category(id: &str) -> bool {
    CATEGORIES.iter().any(|category| category.id == id)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Compose,
    Edit,
    Answer(u64),
    React(MessageId),
    Profile,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tab {
    Gifs,
    Stickers,
    #[default]
    Emoji,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Habits {
    pub tab: Tab,
    pub tone: u8,
    pub folded: BTreeSet<String>,
}

impl Habits {
    pub fn skin_tone(&self) -> SkinTone {
        TONES
            .get(usize::from(self.tone))
            .copied()
            .unwrap_or(SkinTone::Default)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub name: String,
    pub tag: String,
    pub image: Option<String>,
    pub emoji: ReactionEmoji,
    pub locked: bool,
}

impl Choice {
    pub fn names(&self) -> String {
        let listed = match self.image {
            Some(_) => &[],
            None => names::of(&self.tag),
        };
        if listed.is_empty() {
            return format!(":{}:", self.name);
        }
        let listed: Vec<String> = listed.iter().map(|name| format!(":{name}:")).collect();
        listed.join(" ")
    }
}

pub struct Panel {
    pub purpose: Purpose,
    pub tab: Tab,
    pub gifs: Gifs,
    pub emoji: Grid<Choice>,
    pub stickers: Grid<StickerItem>,
    pub query: TextEdit,
    pub choosing_tone: bool,
    pub habits: Habits,
    guild: Option<GuildId>,
    searched: Option<String>,
}

impl Panel {
    pub fn new(purpose: Purpose, habits: Habits, guild: Option<GuildId>, cache: &Cache) -> Self {
        let mut query = TextEdit::new("");
        query.focused = true;
        let mut panel = Self {
            purpose,
            tab: match purpose {
                Purpose::Compose => habits.tab,
                Purpose::Edit | Purpose::Answer(_) | Purpose::React(_) | Purpose::Profile => {
                    Tab::Emoji
                }
            },
            gifs: Gifs::default(),
            emoji: Grid::new(COLUMNS, EMOJI_CELL),
            stickers: Grid::new(STICKER_COLUMNS, STICKER_CELL),
            query,
            choosing_tone: false,
            habits,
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
        let query = self.query.text.trim();
        let folded = &self.habits.folded;
        match self.tab {
            Tab::Emoji if query.is_empty() => {
                let used_in = match self.purpose {
                    Purpose::Compose | Purpose::Edit | Purpose::Answer(_) | Purpose::Profile => {
                        UsedIn::Message
                    }
                    Purpose::React(_) => UsedIn::Reaction,
                };
                let sections = sections(cache, self.guild, used_in, self.habits.skin_tone());
                self.emoji.show(sections, folded);
            }
            Tab::Emoji => {
                let found = search(cache, self.guild, query, self.habits.skin_tone());
                self.emoji.show_found(found);
            }
            Tab::Stickers if query.is_empty() => {
                let sections = stickers::sections(cache, self.guild);
                self.stickers.show(sections, folded);
            }
            Tab::Stickers => {
                let found = stickers::search(cache, self.guild, query);
                self.stickers.show_found(found);
            }
            Tab::Gifs => {}
        }
        self.searched = Some(self.query.text.clone());
        true
    }

    pub fn forget(&mut self) {
        self.searched = None;
    }

    pub fn switch(&mut self, tab: Tab) {
        self.tab = tab;
        self.clear_query();
        self.query.focused = true;
        self.choosing_tone = false;
        self.searched = None;
    }

    pub fn clear_query(&mut self) {
        self.query.clear();
    }

    pub fn fold(&mut self, id: &str) {
        if !self.habits.folded.remove(id) {
            self.habits.folded.insert(id.to_owned());
        }
        self.emoji.lay_out(&self.habits.folded);
        self.stickers.lay_out(&self.habits.folded);
    }

    pub fn chosen(&self) -> Option<&Choice> {
        self.emoji.item(self.emoji.selected()?)
    }

    pub fn choice(&self, tag: &str) -> Option<&Choice> {
        self.emoji
            .sections
            .iter()
            .flat_map(|section| &section.items)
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

fn custom(guild: GuildId, emoji: &GuildEmoji, here: Option<GuildId>, everywhere: bool) -> Choice {
    Choice {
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
        locked: !everywhere && (emoji.animated || Some(guild) != here),
    }
}

pub fn all_standard() -> impl Iterator<Item = &'static emojis::Emoji> {
    emojis::iter().filter(|emoji| is_common(emoji))
}

fn is_common(emoji: &emojis::Emoji) -> bool {
    emoji.unicode_version().major() <= NEWEST_UNICODE
}

fn rank<'a>(mut names: impl Iterator<Item = &'a str> + Clone, query: &str) -> Option<u8> {
    let mut again = names.clone();
    if names.clone().any(|name| name == query) {
        Some(0)
    } else if again.any(|name| name.starts_with(query)) {
        Some(1)
    } else if names.any(|name| name.contains(query)) {
        Some(2)
    } else {
        None
    }
}

pub fn matches(emoji: &emojis::Emoji, query: &str) -> Option<u8> {
    let spoken = emoji.name().replace(' ', "_");
    let names = names::of(emoji.as_str())
        .iter()
        .copied()
        .chain(std::iter::once(spoken.as_str()));
    rank(names, query)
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
    servers(cache, here)
        .into_iter()
        .filter(move |guild| everywhere || Some(guild.id) == here)
        .flat_map(|guild| guild.emojis.iter().map(move |emoji| (guild, emoji)))
        .filter(move |(_, emoji)| emoji.available && (everywhere || !emoji.animated))
}

fn servers(cache: &Cache, here: Option<GuildId>) -> Vec<&GuildInfo> {
    let mut servers: Vec<&GuildInfo> = cache
        .rail()
        .into_iter()
        .flat_map(|entry| match entry {
            RailEntry::Guild(guild) => vec![guild],
            RailEntry::Folder { guilds, .. } => guilds,
        })
        .collect();
    servers.sort_by_key(|guild| Some(guild.id) != here);
    servers
}

fn server_section<T>(guild: &GuildInfo, items: Vec<T>) -> Section<T> {
    let name = guild.name.clone().unwrap_or_default();
    Section {
        id: format!("server-{}", guild.id),
        title: name.clone(),
        face: Face::Server {
            name,
            icon: guild.icon_url(96),
        },
        items,
    }
}

fn sections(
    cache: &Cache,
    here: Option<GuildId>,
    used_in: UsedIn,
    tone: SkinTone,
) -> Vec<Section<Choice>> {
    let everywhere = can_use_everywhere(cache);
    let frequent = Section {
        id: FREQUENT.to_owned(),
        title: "Frequently used".to_owned(),
        face: Face::Icon(&icons::CLOCK),
        items: keys::frequent(cache, here, used_in, crate::state::unix_ms()).collect(),
    };
    let custom = servers(cache, here).into_iter().map(|guild| {
        let emoji = guild.emojis.iter().filter(|emoji| emoji.available);
        let choices = emoji.map(|emoji| custom(guild.id, emoji, here, everywhere));
        server_section(guild, choices.collect())
    });
    let standard = CATEGORIES.iter().map(|category| Section {
        id: category.id.to_owned(),
        title: category.title.to_owned(),
        face: Face::Icon(category.icon),
        items: category
            .groups
            .iter()
            .flat_map(|group| group.emojis())
            .filter(|emoji| is_common(emoji))
            .map(|emoji| standard(emoji.with_skin_tone(tone).unwrap_or(emoji)))
            .collect(),
    });
    std::iter::once(frequent)
        .chain(custom)
        .chain(standard)
        .filter(|section| !section.items.is_empty())
        .collect()
}

fn search(cache: &Cache, here: Option<GuildId>, query: &str, tone: SkinTone) -> Vec<Choice> {
    let query = query.trim_matches(':').to_lowercase().replace(' ', "_");
    let everywhere = can_use_everywhere(cache);
    let custom = servers(cache, here).into_iter().flat_map(|guild| {
        let emoji = guild.emojis.iter().filter(|emoji| emoji.available);
        emoji
            .filter_map(|emoji| {
                let name = emoji.name.to_lowercase();
                let rank = rank(std::iter::once(name.as_str()), &query)?;
                Some((rank, custom(guild.id, emoji, here, everywhere)))
            })
            .collect::<Vec<_>>()
    });
    let standard = all_standard().filter_map(|emoji| {
        let rank = matches(emoji, &query)?;
        let toned = emoji.with_skin_tone(tone).unwrap_or(emoji);
        Some((rank, standard(toned)))
    });
    let mut found: Vec<(u8, Choice)> = custom.chain(standard).collect();
    found.sort_by_key(|(rank, choice)| (choice.locked, *rank));
    found.into_iter().map(|(_, choice)| choice).collect()
}

#[cfg(test)]
mod tests;
