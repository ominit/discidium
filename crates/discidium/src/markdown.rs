use std::cell::RefCell;

use discidium_core::model::{ChannelId, UserId};
use rune_highlights::{Highlighter, Lang};

use crate::format::Names;
use crate::images::{AVATAR_PT, EMOJI_PT};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    Spoiler,
    Link,
    Mention(Option<u32>),
    PersonMention(Option<u32>),
    Time,
    Heading(u8),
    Subtext,
    Syntax(Syntax),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Syntax {
    Keyword,
    String,
    Comment,
    Number,
    Function,
    Type,
    Property,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Block {
    Code,
    Quote,
}

pub struct Piece {
    pub block: Option<Block>,
    pub body: Rendered,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rendered {
    pub text: String,
    pub styles: Vec<(usize, usize, Style)>,
    pub emojis: Vec<(usize, usize, Emoji)>,
    pub targets: Vec<(usize, String)>,
    pub people: Vec<Person>,
    pub channels: Vec<(usize, usize, ChannelId)>,
    pub blocks: Vec<(usize, usize, Block)>,
    pub counts_from: Vec<i64>,
    pub times: Vec<(usize, usize, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Person {
    pub start: usize,
    pub end: usize,
    pub id: UserId,
    pub avatar: Option<String>,
}

impl Rendered {
    pub fn link_target(&self, start: usize, end: usize) -> Option<&str> {
        self.targets
            .iter()
            .find(|(at, _)| *at == start)
            .map(|(_, url)| url.as_str())
            .or_else(|| self.text.get(start..end))
    }
}

impl Rendered {
    pub fn pieces(&self) -> Vec<Piece> {
        let mut pieces = Vec::new();
        let mut at = 0;
        for &(start, end, block) in &self.blocks {
            self.push_text(at, start, &mut pieces);
            pieces.push(Piece {
                block: Some(block),
                body: self.slice(start, end),
            });
            at = end;
        }
        self.push_text(at, self.text.len(), &mut pieces);
        pieces
    }

    fn push_text(&self, start: usize, end: usize, pieces: &mut Vec<Piece>) {
        let text = self.text.get(start..end).unwrap_or_default();
        let after_block = start > 0;
        let before_block = end < self.text.len();
        let trimmed = if after_block {
            text.strip_prefix('\n').unwrap_or(text)
        } else {
            text
        };
        let start = end - trimmed.len();
        let trimmed = if before_block {
            trimmed.strip_suffix('\n').unwrap_or(trimmed)
        } else {
            trimmed
        };
        if !trimmed.is_empty() {
            pieces.push(Piece {
                block: None,
                body: self.slice(start, start + trimmed.len()),
            });
        }
    }

    fn slice(&self, start: usize, end: usize) -> Self {
        let inside = |from: usize, to: usize| from >= start && to <= end;
        Self {
            text: self.text.get(start..end).unwrap_or_default().to_owned(),
            styles: self
                .styles
                .iter()
                .filter_map(|&(from, to, style)| {
                    let (from, to) = (from.max(start), to.min(end));
                    (from < to).then(|| (from - start, to - start, style))
                })
                .collect(),
            emojis: self
                .emojis
                .iter()
                .filter(|(from, to, _)| inside(*from, *to))
                .map(|(from, to, emoji)| (from - start, to - start, emoji.clone()))
                .collect(),
            targets: self
                .targets
                .iter()
                .filter(|(at, _)| inside(*at, *at))
                .map(|(at, url)| (at - start, url.clone()))
                .collect(),
            people: self
                .people
                .iter()
                .filter(|person| inside(person.start, person.end))
                .map(|person| Person {
                    start: person.start - start,
                    end: person.end - start,
                    ..person.clone()
                })
                .collect(),
            channels: self
                .channels
                .iter()
                .filter(|(from, to, _)| inside(*from, *to))
                .map(|(from, to, channel)| (from - start, to - start, *channel))
                .collect(),
            blocks: Vec::new(),
            counts_from: Vec::new(),
            times: self
                .times
                .iter()
                .filter(|(from, to, _)| inside(*from, *to))
                .map(|(from, to, full)| (from - start, to - start, full.clone()))
                .collect(),
        }
    }

    pub fn images(&self) -> impl Iterator<Item = (String, f32)> {
        self.emojis
            .iter()
            .map(|(_, _, emoji)| (emoji.url(), EMOJI_PT))
            .chain(
                self.people
                    .iter()
                    .filter_map(|person| Some((person.avatar.clone()?, AVATAR_PT))),
            )
    }

    pub fn faces(&self) -> impl Iterator<Item = &str> {
        self.people
            .iter()
            .filter_map(|person| person.avatar.as_deref())
    }

    pub fn only_emoji(&self) -> bool {
        if self
            .styles
            .iter()
            .any(|(_, _, style)| *style == Style::Code)
            || !self.blocks.is_empty()
        {
            return false;
        }
        let mut rest = std::borrow::Cow::Borrowed(&self.text);
        for &(start, end, _) in self.emojis.iter().rev() {
            rest.to_mut().replace_range(start..end, "");
        }
        crate::emoji::names::count_if_only(&rest)
            .map(|standard| standard + self.emojis.len())
            .is_some_and(|count| (1..=JUMBO_LIMIT).contains(&count))
    }
}

const JUMBO_LIMIT: usize = 30;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Emoji {
    pub id: u64,
    pub name: String,
    pub animated: bool,
}

impl Emoji {
    pub fn parse(inner: &str) -> Option<Self> {
        let (animated, emoji) = match inner.strip_prefix("a:") {
            Some(emoji) => (true, emoji),
            None => (false, inner.strip_prefix(':')?),
        };
        let (name, id) = emoji.split_once(':')?;
        if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
            return None;
        }
        Some(Self {
            id: id.parse().ok()?,
            name: name.to_owned(),
            animated,
        })
    }

    pub fn url(&self) -> String {
        Self::url_for(self.id, self.animated)
    }

    pub fn url_for(id: u64, animated: bool) -> String {
        let extension = if animated { "gif" } else { "png" };
        format!("https://cdn.discordapp.com/emojis/{id}.{extension}?size=48")
    }
}

const WRAPPERS: [(&str, Style); 6] = [
    ("**", Style::Bold),
    ("__", Style::Underline),
    ("~~", Style::Strike),
    ("||", Style::Spoiler),
    ("*", Style::Italic),
    ("_", Style::Italic),
];

pub fn render(input: &str) -> Rendered {
    render_with(input, &Names::none())
}

pub fn render_with(input: &str, names: &Names<'_>) -> Rendered {
    let mut out = Rendered::default();
    parse(input, &mut out, names, true);
    out
}

#[derive(Default)]
struct Lines {
    checked: bool,
    quote_all: bool,
    style: Option<(usize, Style)>,
    quoted: bool,
}

impl Lines {
    fn close(&mut self, out: &mut Rendered) {
        if let Some((start, style)) = self.style.take() {
            out.styles.push((start, out.text.len(), style));
        }
        if std::mem::take(&mut self.quoted)
            && let Some((_, end, _)) = out.blocks.last_mut()
        {
            *end = out.text.len();
        }
    }

    fn open<'a>(&mut self, rest: &'a str, out: &mut Rendered) -> &'a str {
        self.checked = true;
        let mut rest = rest;
        if let Some(after) = rest.strip_prefix(">>> ") {
            self.quote_all = true;
            rest = after;
        }
        let quoted = self.quote_all || rest.starts_with("> ");
        if quoted {
            rest = rest.strip_prefix("> ").unwrap_or(rest);
            self.quoted = true;
            let start = out.text.len();
            let continues = out
                .blocks
                .last()
                .is_some_and(|(_, end, block)| *block == Block::Quote && end + 1 == start);
            if !continues {
                out.blocks.push((start, start, Block::Quote));
            }
        }
        for (marker, style) in [
            ("### ", Style::Heading(3)),
            ("## ", Style::Heading(2)),
            ("# ", Style::Heading(1)),
            ("-# ", Style::Subtext),
        ] {
            if let Some(after) = rest.strip_prefix(marker) {
                self.style = Some((out.text.len(), style));
                return after;
            }
        }
        if let Some(after) = rest.strip_prefix("- ").or_else(|| rest.strip_prefix("* ")) {
            out.text.push_str("• ");
            return after;
        }
        rest
    }
}

fn parse(input: &str, out: &mut Rendered, names: &Names<'_>, top: bool) {
    let mut rest = input;
    let mut lines = Lines::default();
    while !rest.is_empty() {
        if top && !lines.checked && (out.text.is_empty() || out.text.ends_with('\n')) {
            rest = lines.open(rest, out);
        }
        let Some(ch) = rest.chars().next() else {
            break;
        };
        if let Some((consumed, language, code)) = code_block(rest) {
            let start = out.text.len();
            if top && !lines.quoted && !code.is_empty() {
                out.text.push_str(code);
                out.blocks.push((start, out.text.len(), Block::Code));
            } else {
                push_styled(out, code, Style::Code);
            }
            highlight(out, start, language, code);
            rest = rest.get(consumed..).unwrap_or_default();
            continue;
        }
        if let Some(after) = rest.strip_prefix('`')
            && let Some(end) = after.find('`')
            && end > 0
        {
            push_styled(out, after.get(..end).unwrap_or_default(), Style::Code);
            rest = after.get(end + 1..).unwrap_or_default();
            continue;
        }
        if let Some(inner) = rest
            .strip_prefix('<')
            .and_then(|after| after.split_once('>'))
            .map(|(inner, _)| inner)
        {
            let after = rest.get(inner.len() + 2..).unwrap_or_default();
            if let Some(emoji) = Emoji::parse(inner) {
                let start = out.text.len();
                out.text.push(':');
                out.text.push_str(&emoji.name);
                out.text.push(':');
                out.emojis.push((start, out.text.len(), emoji));
                rest = after;
                continue;
            }
            if let Some(mention) = names.mention(inner) {
                let start = out.text.len();
                push_styled(out, &mention, names.mention_style(inner));
                if let Some(id) = Names::person(inner) {
                    out.people.push(Person {
                        start,
                        end: out.text.len(),
                        id,
                        avatar: (names.avatar)(id),
                    });
                }
                if let Some(id) = Names::channel(inner) {
                    out.channels.push((start, out.text.len(), id));
                }
                rest = after;
                continue;
            }
            if let Some(tag) = names.time(inner) {
                let start = out.text.len();
                push_styled(out, &tag.text, Style::Time);
                out.times.push((start, out.text.len(), tag.full));
                out.counts_from.extend(tag.counts_from);
                rest = after;
                continue;
            }
            if (inner.starts_with("https://") || inner.starts_with("http://"))
                && !inner.contains(char::is_whitespace)
            {
                push_styled(out, inner, Style::Link);
                rest = after;
                continue;
            }
        }
        if let Some((consumed, label, url)) = masked_link(rest) {
            let start = out.text.len();
            parse(label, out, names, false);
            out.styles.push((start, out.text.len(), Style::Link));
            out.targets.push((start, url.to_owned()));
            rest = rest.get(consumed..).unwrap_or_default();
            continue;
        }
        if rest.starts_with("https://") || rest.starts_with("http://") {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            push_styled(out, rest.get(..end).unwrap_or_default(), Style::Link);
            rest = rest.get(end..).unwrap_or_default();
            continue;
        }
        if let Some((consumed, inner, style)) = wrapped(rest, out.text.chars().last()) {
            let start = out.text.len();
            parse(inner, out, names, false);

            out.styles.push((start, out.text.len(), style));
            rest = rest.get(consumed..).unwrap_or_default();
            continue;
        }
        if ch == '\n' {
            lines.close(out);
            lines.checked = false;
        }
        out.text.push(ch);
        rest = rest.get(ch.len_utf8()..).unwrap_or_default();
    }
    lines.close(out);
}

fn masked_link(rest: &str) -> Option<(usize, &str, &str)> {
    let after = rest.strip_prefix('[')?;
    let close = after.find("](")?;
    let label = after.get(..close)?;
    let tail = after.get(close + 2..)?;
    let mut depth = 0_u32;
    let end = tail.char_indices().find_map(|(index, c)| match c {
        '(' => {
            depth += 1;
            None
        }
        ')' if depth == 0 => Some(index),
        ')' => {
            depth -= 1;
            None
        }
        _ => None,
    })?;
    let url = tail.get(..end)?.trim_matches(['<', '>']);
    let label_is_url = {
        let label = label.trim();
        label.starts_with("https://") || label.starts_with("http://")
    };
    let valid = !label.trim().is_empty()
        && !label_is_url
        && !label.contains(['[', ']', '\n'])
        && (url.starts_with("https://") || url.starts_with("http://"))
        && !url.contains(char::is_whitespace);
    valid.then_some((close + end + 4, label, url))
}

fn push_styled(out: &mut Rendered, text: &str, style: Style) {
    let start = out.text.len();
    out.text.push_str(text);
    out.styles.push((start, out.text.len(), style));
}

fn code_block(rest: &str) -> Option<(usize, &str, &str)> {
    let after = rest.strip_prefix("```")?;
    let end = after.find("```")?;
    let body = after.get(..end)?;
    let (language, body) = match body.split_once('\n') {
        Some((language, code)) if !language.contains(char::is_whitespace) => (language, code),
        Some(_) | None => ("", body),
    };
    Some((end + 6, language, body.trim_end_matches('\n')))
}

fn syntax(name: &str) -> Option<Syntax> {
    let family = name.split('.').next().unwrap_or(name);
    Some(match family {
        "keyword" => Syntax::Keyword,
        "string" => Syntax::String,
        "comment" => Syntax::Comment,
        "number" | "boolean" | "constant" => Syntax::Number,
        "function" | "constructor" => Syntax::Function,
        "type" | "enum" | "namespace" => Syntax::Type,
        "tag" | "attribute" | "property" | "variant" => Syntax::Property,
        _ => return None,
    })
}

fn highlight(out: &mut Rendered, start: usize, language: &str, code: &str) {
    thread_local! {
        static HIGHLIGHTER: RefCell<Highlighter> = RefCell::new(Highlighter::new());
    }
    let Some(lang) = Lang::from_name(language) else {
        return;
    };
    let tokens = HIGHLIGHTER.with_borrow_mut(|lexer| lexer.highlight(lang, code));
    for (range, token) in tokens {
        if let Some(kind) = syntax(token.name()) {
            out.styles
                .push((start + range.start, start + range.end, Style::Syntax(kind)));
        }
    }
}

fn wrapped(rest: &str, before: Option<char>) -> Option<(usize, &str, Style)> {
    for (marker, style) in WRAPPERS {
        let Some(after) = rest.strip_prefix(marker) else {
            continue;
        };
        if after.starts_with(char::is_whitespace) || after.starts_with(marker) {
            continue;
        }
        if marker == "_" && before.is_some_and(char::is_alphanumeric) {
            continue;
        }
        let Some(mut end) = after.find(marker) else {
            continue;
        };
        let repeat = marker.chars().next().unwrap_or('*');
        while after
            .get(end + marker.len()..)
            .is_some_and(|tail| tail.starts_with(repeat))
        {
            end += 1;
        }
        let inner = after.get(..end)?;
        if inner.is_empty() || inner.ends_with(char::is_whitespace) {
            continue;
        }
        let consumed = marker.len() * 2 + end;
        if marker == "_"
            && rest
                .get(consumed..)
                .and_then(|tail| tail.chars().next())
                .is_some_and(char::is_alphanumeric)
        {
            continue;
        }
        return Some((consumed, inner, style));
    }
    None
}

#[cfg(test)]
mod tests;
