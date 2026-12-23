use discidium_core::Cache;
use discidium_core::model::GuildId;
use rune::TextEdit;

use crate::emoji::{names, usable};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    Standard(&'static str),
    Custom(String),
}

pub fn find(cache: &Cache, here: Option<GuildId>, name: &str) -> Option<Found> {
    if let Some(emoji) = names::find(&name.to_lowercase()) {
        return Some(Found::Standard(emoji));
    }
    usable(cache, here)
        .find(|(_, emoji)| emoji.name == name)
        .map(|(_, emoji)| Found::Custom(emoji.tag()))
}

const fn is_name_char(c: char) -> bool {
    matches!(c, 'a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '+' | '-' | 'ñ')
}

pub fn finish_typed(edit: &mut TextEdit, find: impl Fn(&str) -> Option<Found>) {
    let (start, end) = edit.range();
    let Some((name, before)) = edit
        .text
        .get(..end)
        .filter(|_| start == end)
        .and_then(|typed| typed.strip_suffix(':'))
        .and_then(|typed| {
            let open = typed.rfind(':')?;
            Some((typed.get(open + 1..)?, typed.get(..open)?))
        })
    else {
        return;
    };
    let open = before.len();
    let in_pill = edit
        .pills()
        .any(|(range, _)| range.start < end && open < range.end);
    if in_pill || !name.chars().all(is_name_char) || before.matches('`').count() % 2 == 1 {
        return;
    }
    match find(name) {
        Some(Found::Standard(emoji)) => {
            edit.set_selection(open, end);
            edit.insert(emoji);
        }
        Some(Found::Custom(tag)) => {
            let label = format!(":{name}:");
            edit.replace_with_pill(open..end, tag, &label);
        }
        None => {}
    }
}

pub fn replace_all(text: &str, find: impl Fn(&str) -> Option<Found>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let kept = untouched(rest);
        if kept > 0 {
            let (skipped, after) = rest.split_at(kept);
            out.push_str(skipped);
            rest = after;
            continue;
        }
        let found = rest
            .strip_prefix(':')
            .and_then(|after| after.split_once(':'))
            .filter(|(name, _)| name.chars().all(is_name_char))
            .and_then(|(name, after)| Some((find(name)?, after)));
        match found {
            Some((found, after)) => {
                match found {
                    Found::Standard(emoji) => out.push_str(emoji),
                    Found::Custom(tag) => out.push_str(&tag),
                }
                rest = after;
            }
            None => {
                out.push(c);
                rest = rest.get(c.len_utf8()..).unwrap_or_default();
            }
        }
    }
    out
}

fn untouched(rest: &str) -> usize {
    for fence in ["```", "`"] {
        if let Some(after) = rest.strip_prefix(fence)
            && let Some(end) = after.find(fence)
        {
            return end + fence.len() * 2;
        }
    }
    if rest.starts_with("https://") || rest.starts_with("http://") {
        return rest.find(char::is_whitespace).unwrap_or(rest.len());
    }
    if rest.starts_with('<')
        && let Some(end) = rest.find('>')
        && !rest
            .get(..end)
            .is_some_and(|tag| tag.contains(char::is_whitespace))
    {
        return end + 1;
    }
    0
}

#[cfg(test)]
mod tests;
