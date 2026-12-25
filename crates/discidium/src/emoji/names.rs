use std::collections::HashMap;
use std::sync::LazyLock;

const TABLE: &str = include_str!("../../assets/emoji/names.tsv");
const LONGEST: usize = 10;

struct Names {
    by_name: HashMap<&'static str, &'static str>,
    by_emoji: HashMap<&'static str, Vec<&'static str>>,
}

static NAMES: LazyLock<Names> = LazyLock::new(|| {
    let mut names = Names {
        by_name: HashMap::new(),
        by_emoji: HashMap::new(),
    };
    for (emoji, listed) in TABLE.lines().filter_map(|line| line.split_once('\t')) {
        let emoji = emojis::get(emoji).map_or(emoji, emojis::Emoji::as_str);
        let listed: Vec<&'static str> = listed.split(' ').collect();
        for name in &listed {
            names.by_name.insert(name, emoji);
        }
        names.by_emoji.insert(emoji, listed);
    }
    names
});

pub fn find(name: &str) -> Option<&'static str> {
    NAMES.by_name.get(name).copied()
}

pub fn of(emoji: &str) -> &'static [&'static str] {
    NAMES.by_emoji.get(emoji).map_or(&[], Vec::as_slice)
}

pub fn leading(text: &str) -> Option<(&'static emojis::Emoji, usize)> {
    let mut chars = text.chars();
    let plain = chars.next()?.is_ascii() && chars.next().is_none_or(|next| next.is_ascii());
    if plain {
        return None;
    }
    text.char_indices()
        .map(|(index, c)| index + c.len_utf8())
        .take(LONGEST)
        .filter_map(|end| Some((emojis::get(text.get(..end)?)?, end)))
        .last()
}

pub fn count_if_only(text: &str) -> Option<usize> {
    let mut rest = text.trim_start();
    let mut count = 0;
    while !rest.is_empty() {
        let (_, taken) = leading(rest)?;
        count += 1;
        rest = rest.get(taken..).unwrap_or_default().trim_start();
    }
    Some(count)
}

#[cfg(test)]
mod tests;
