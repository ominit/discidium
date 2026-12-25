use std::collections::BTreeSet;

use discidium_core::Cache;
use discidium_core::model::{Channel, ListItem, User, UserId};
use rune::TextEdit;

use crate::format::Names;
use crate::snapshot::AVATAR_SIZE;
use crate::state::ClientScreen;

const LIMIT: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    pub start: usize,
    pub end: usize,
    pub items: Vec<CompletionItem>,
    pub index: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Person,
    Channel,
    Emoji,
    Glyph,
    Command,
    Everyone,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionItem {
    pub kind: ItemKind,
    pub tag: String,
    pub label: String,
    pub detail: Option<String>,
    pub avatar: Option<String>,
    pub seed: u64,
}

impl Completion {
    pub fn selected(&self) -> Option<&CompletionItem> {
        self.items.get(self.index)
    }

    pub fn step(&mut self, forward: bool) {
        let count = self.items.len().max(1);
        self.index = if forward {
            (self.index + 1) % count
        } else {
            (self.index + count - 1) % count
        };
    }
}

pub fn token(edit: &TextEdit) -> Option<(usize, usize, char, String)> {
    let (start, end) = edit.range();
    if start != end {
        return None;
    }
    let before = edit.text.get(..end)?;
    let token_start = before
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace())
        .map_or(0, |(index, c)| index + c.len_utf8());
    let token = before.get(token_start..)?;
    let sigil = token
        .chars()
        .next()
        .filter(|c| matches!(c, '@' | '#' | ':'))?;
    let query = token.get(sigil.len_utf8()..)?;
    if query.contains(['@', '#', ':', '<', '>']) || (sigil == ':' && query.chars().count() < 2) {
        return None;
    }
    if edit
        .pills()
        .any(|(range, _)| range.start < end && token_start < range.end)
    {
        return None;
    }
    Some((token_start, end, sigil, query.to_lowercase()))
}

pub fn command_query(edit: &TextEdit) -> Option<String> {
    let (start, end) = edit.range();
    if start != end || end != edit.text.len() || edit.text.contains('\n') {
        return None;
    }
    edit.text.strip_prefix('/').map(str::to_lowercase)
}

fn commands(cache: &Cache, channel: &Channel, query: &str) -> Vec<CompletionItem> {
    let mut ranked: Vec<(u8, CompletionItem)> = cache
        .commands(channel.id)
        .filter_map(|command| {
            Some((
                rank(&[&command.name], query)?,
                CompletionItem {
                    kind: ItemKind::Command,
                    tag: command.key(),
                    label: format!("/{}", command.name),
                    detail: Some(format!("{} ({})", command.description, command.app)),
                    avatar: None,
                    seed: 0,
                },
            ))
        })
        .collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked
        .into_iter()
        .take(LIMIT)
        .map(|(_, item)| item)
        .collect()
}

pub fn complete(cache: &Cache, channel: &Channel, edit: &TextEdit) -> Option<Completion> {
    if let Some(query) = command_query(edit) {
        let items = commands(cache, channel, &query);
        return (!items.is_empty()).then_some(Completion {
            start: 0,
            end: edit.text.len(),
            items,
            index: 0,
        });
    }
    let (start, end, sigil, query) = token(edit)?;
    let items = match sigil {
        '@' => people(cache, channel, &query),
        '#' => channels(cache, channel, &query),
        ':' => emojis(cache, channel, &query),
        _ => Vec::new(),
    };
    (!items.is_empty()).then_some(Completion {
        start,
        end,
        items,
        index: 0,
    })
}

fn rank(names: &[&str], query: &str) -> Option<u8> {
    let lowered: Vec<String> = names.iter().map(|name| name.to_lowercase()).collect();
    if lowered.iter().any(|name| name.starts_with(query)) {
        Some(0)
    } else if lowered.iter().any(|name| name.contains(query)) {
        Some(1)
    } else {
        None
    }
}

fn people(cache: &Cache, channel: &Channel, query: &str) -> Vec<CompletionItem> {
    let guild = channel.guild_id;
    let authors = cache
        .messages(channel.id)
        .into_iter()
        .flat_map(|messages| messages.entries().iter().rev())
        .map(|entry| &entry.message.author);
    let members: Vec<&User> = match guild {
        Some(guild) => cache
            .member_list(guild)
            .into_iter()
            .filter_map(|item| match item {
                ListItem::Member(member) => Some(&member.user),
                ListItem::Group(_) => None,
            })
            .collect(),
        None => cache.recipients(channel),
    };
    let mut seen = BTreeSet::new();
    let users: Vec<&User> = authors
        .chain(members)
        .filter(|user| seen.insert(user.id))
        .map(|user| cache.user(user.id).unwrap_or(user))
        .collect();

    let nick = |id: UserId| guild.and_then(|guild| cache.nickname(guild, id));
    let mut ranked: Vec<(u8, String, CompletionItem)> = users
        .into_iter()
        .filter_map(|user| {
            let shown = nick(user.id).unwrap_or_else(|| user.display_name());
            let rank = rank(&[shown, user.display_name(), &user.username], query)?;
            Some((
                rank,
                shown.to_lowercase(),
                CompletionItem {
                    kind: ItemKind::Person,
                    tag: format!("<@{}>", user.id),
                    label: format!("@{shown}"),
                    detail: Some(user.username.clone()),
                    avatar: user.avatar_url(64),
                    seed: user.id.get(),
                },
            ))
        })
        .collect();
    if guild.is_some() {
        for (special, detail) in [
            ("everyone", "Notify everyone who can see the channel"),
            ("here", "Notify everyone online who can see the channel"),
        ] {
            if special.starts_with(query) {
                ranked.push((
                    2,
                    special.to_owned(),
                    CompletionItem {
                        kind: ItemKind::Everyone,
                        tag: format!("@{special}"),
                        label: format!("@{special}"),
                        detail: Some(detail.to_owned()),

                        avatar: None,
                        seed: 0,
                    },
                ));
            }
        }
    }
    ranked.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    ranked
        .into_iter()
        .take(LIMIT)
        .map(|(_, _, item)| item)
        .collect()
}

fn channels(cache: &Cache, channel: &Channel, query: &str) -> Vec<CompletionItem> {
    let Some(guild) = channel.guild_id else {
        return Vec::new();
    };
    let mut ranked: Vec<(u8, usize, CompletionItem)> = cache
        .channel_entries(guild)
        .into_iter()
        .enumerate()
        .filter(|(_, entry)| entry.channel.kind.has_text())
        .filter_map(|(order, entry)| {
            let name = entry.channel.name.as_deref()?;
            let rank = rank(&[name], query)?;
            Some((
                rank,
                order,
                CompletionItem {
                    kind: ItemKind::Channel,
                    tag: format!("<#{}>", entry.channel.id),
                    label: format!("#{name}"),
                    detail: entry
                        .channel
                        .parent_id
                        .and_then(|parent| cache.channel(parent))
                        .and_then(|parent| parent.name.clone()),
                    avatar: None,
                    seed: entry.channel.id.get(),
                },
            ))
        })
        .collect();
    ranked.sort_by_key(|(rank, order, _)| (*rank, *order));
    ranked
        .into_iter()
        .take(LIMIT)
        .map(|(_, _, item)| item)
        .collect()
}

fn emojis(cache: &Cache, channel: &Channel, query: &str) -> Vec<CompletionItem> {
    let here = channel.guild_id;
    let mut ranked: Vec<(bool, u8, String, CompletionItem)> = crate::emoji::usable(cache, here)
        .filter_map(|(guild, emoji)| {
            let elsewhere = Some(guild.id) != here;
            let rank = rank(&[&emoji.name], query)?;

            Some((
                elsewhere,
                rank,
                emoji.name.to_lowercase(),
                CompletionItem {
                    kind: ItemKind::Emoji,
                    tag: emoji.tag(),
                    label: format!(":{}:", emoji.name),
                    detail: guild.name.clone(),
                    avatar: Some(crate::markdown::Emoji::url_for(
                        emoji.id.get(),
                        emoji.animated,
                    )),
                    seed: emoji.id.get(),
                },
            ))
        })
        .collect();
    ranked.extend(crate::emoji::all_standard().filter_map(|emoji| {
        let rank = crate::emoji::matches(emoji, query)?;
        let choice = crate::emoji::standard(emoji);
        Some((
            false,
            rank,
            choice.name.clone(),
            CompletionItem {
                kind: ItemKind::Glyph,
                tag: choice.tag,
                label: format!(":{}:", choice.name),
                detail: None,
                avatar: None,
                seed: 0,
            },
        ))
    }));
    ranked.sort_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
    ranked
        .into_iter()
        .take(LIMIT)
        .map(|(_, _, _, item)| item)
        .collect()
}

pub fn inside(tag: &str) -> Option<&str> {
    tag.strip_prefix('<')?.strip_suffix('>')
}

impl ClientScreen {
    pub fn mentioned_faces(&self, edit: &TextEdit) -> Vec<(String, String)> {
        let cache = self.session.cache();
        let face = |tag: &str| {
            let person = Names::person(inside(tag)?)?;
            cache.user(person)?.avatar_url(AVATAR_SIZE)
        };
        edit.pills()
            .filter_map(|(_, tag)| Some((tag.to_owned(), face(tag)?)))
            .collect()
    }
}

pub fn with_pills(raw: &str, names: &Names<'_>) -> TextEdit {
    let mut edit = TextEdit::new("");
    insert_with_pills(&mut edit, raw, names);
    edit
}

pub fn insert_with_pills(edit: &mut TextEdit, raw: &str, names: &Names<'_>) {
    let mut tags = Vec::new();
    let mut offset = 0;
    while let Some(open) = raw.get(offset..).and_then(|rest| rest.find('<')) {
        let start = offset + open;
        let Some(close) = raw.get(start..).and_then(|rest| rest.find('>')) else {
            break;
        };
        let end = start + close + 1;
        let inner = raw.get(start + 1..end - 1).unwrap_or_default();
        let label = names.mention(inner).or_else(|| {
            crate::markdown::Emoji::parse(inner).map(|emoji| format!(":{}:", emoji.name))
        });
        if let Some(label) = label {
            tags.push((start..end, raw.get(start..end).unwrap_or_default(), label));
            offset = end;
        } else {
            offset = start + 1;
        }
    }
    edit.insert(raw);
    let end = edit.range().1;
    let start = end.saturating_sub(raw.len());
    let after = edit.text.len() - end;
    for (range, tag, label) in tags.into_iter().rev() {
        edit.replace_with_pill(start + range.start..start + range.end, tag, &label);
    }
    edit.set_caret(edit.text.len() - after);
}

pub fn expand_pills(edit: &TextEdit) -> String {
    let mut out = String::with_capacity(edit.text.len());
    let mut last = 0;
    for (range, tag) in edit.pills() {
        out.push_str(edit.text.get(last..range.start).unwrap_or_default());
        out.push_str(tag);
        last = range.end;
    }
    out.push_str(edit.text.get(last..).unwrap_or_default());
    out
}

#[cfg(test)]
mod tests;
