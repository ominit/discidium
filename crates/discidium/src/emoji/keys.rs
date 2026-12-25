use discidium_core::Cache;
use discidium_core::model::{GuildId, ReactionEmoji, UsedIn};

use super::{Choice, can_use_everywhere, custom, names, standard};
use crate::markdown::Emoji;

pub fn of(emoji: &ReactionEmoji) -> Option<String> {
    match emoji.id {
        Some(id) => Some(id.to_string()),
        None => standard_key(emoji.name.as_deref()?),
    }
}

fn standard_key(emoji: &str) -> Option<String> {
    let known = emojis::get(emoji).map_or(emoji, emojis::Emoji::as_str);
    names::of(known).first().map(|name| (*name).to_owned())
}

pub fn in_text(text: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let tag = rest.strip_prefix('<').and_then(|rest| rest.split_once('>'));
        let (key, used) = if let Some((inner, _)) = tag
            && let Some(emoji) = Emoji::parse(inner)
        {
            (Some(emoji.id.to_string()), inner.len() + 2)
        } else if let Some((emoji, length)) = names::leading(rest) {
            (standard_key(emoji.as_str()), length)
        } else {
            (None, first.len_utf8())
        };
        if let Some(key) = key.filter(|key| !keys.contains(key)) {
            keys.push(key);
        }
        rest = rest.get(used..).unwrap_or_default();
    }
    keys
}

pub fn frequent(
    cache: &Cache,
    here: Option<GuildId>,
    used_in: UsedIn,
    now_ms: u64,
) -> impl Iterator<Item = Choice> {
    let everywhere = can_use_everywhere(cache);
    cache
        .frequent_emoji(used_in, now_ms)
        .into_iter()
        .filter_map(move |key| {
            if let Some(name) = names::find(key) {
                return emojis::get(name).map(standard);
            }
            let id: u64 = key.parse().ok()?;
            cache.guilds().find_map(|guild| {
                let emoji = guild.emojis.iter().find(|emoji| emoji.id.get() == id)?;
                emoji
                    .available
                    .then(|| custom(guild.id, emoji, here, everywhere))
            })
        })
}

#[cfg(test)]
mod tests;
