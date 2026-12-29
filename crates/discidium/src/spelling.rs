use std::cell::RefCell;
use std::ops::Range;
use std::sync::Arc;

use rune::live::Wake;

use crate::state;

const ENOUGH_WORDS: usize = 4;
const ONLY_ENGLISH: [&str; 36] = [
    "about", "and", "because", "but", "can't", "could", "didn't", "doesn't", "don't", "from",
    "gonna", "how", "i'll", "i'm", "i've", "if", "isn't", "it", "it's", "not", "our", "she",
    "should", "that", "that's", "the", "their", "there", "they", "this", "what", "when", "who",
    "why", "with", "you",
];

pub struct Spelling {
    answers: Arc<Wake>,
    last: RefCell<Checked>,
}

#[derive(Default)]
struct Checked {
    text: String,
    misspelled: Vec<(usize, usize)>,
    unchecked: Vec<Range<usize>>,
}

impl Spelling {
    pub fn new(wake: state::Wake) -> Self {
        Self {
            answers: Wake::new(wake),
            last: RefCell::default(),
        }
    }

    pub fn answered(&self) -> bool {
        self.answers.take_visible()
    }

    pub fn unchecked(&self, text: &str) -> Vec<Range<usize>> {
        let misspelled = rune::spell::misspelled(text, Some(&self.answers));
        if misspelled.is_empty() {
            return Vec::new();
        }
        let mut last = self.last.borrow_mut();
        if last.text != text || *last.misspelled != *misspelled {
            *last = Checked {
                text: text.to_owned(),
                misspelled: misspelled.to_vec(),
                unchecked: unchecked(text, &misspelled, &rune::spell::languages()),
            };
        }
        last.unchecked.clone()
    }
}

fn is_english(tag: &str) -> bool {
    tag.split(['-', '_']).next() == Some("en")
}

pub fn needs_dictionary() -> bool {
    cfg!(target_os = "linux") && rune::spell::languages().is_empty()
}

#[derive(Clone, Copy, Default)]
struct Count {
    words: usize,
    misspelled: usize,
    english: bool,
}

impl Count {
    fn add(&mut self, word: &Word) {
        self.words += 1;
        self.misspelled += usize::from(word.misspelled);
        self.english |= word.english;
    }

    const fn is_foreign(self) -> bool {
        !self.english && self.misspelled * 2 > self.words
    }
}

struct Word {
    range: Range<usize>,
    latin: bool,
    english: bool,
    misspelled: bool,
}

fn unchecked(text: &str, misspelled: &[(usize, usize)], languages: &[String]) -> Vec<Range<usize>> {
    let english = languages.is_empty() || languages.iter().any(|tag| is_english(tag));
    let english_only = !languages.is_empty() && languages.iter().all(|tag| is_english(tag));
    let code = code(text);
    let mut skipped = code.clone();
    let mut lines = Vec::new();
    let mut start = 0;
    for line in text.split('\n') {
        let mut words = Vec::new();
        for (range, token) in tokens(line, start) {
            if touches(&code, |code| (code.start, code.end), &range) {
                continue;
            }
            if !is_prose(token) {
                skipped.push(range);
                continue;
            }
            let mut letters = token.chars().filter(|c| c.is_alphabetic());
            let (Some(first), Some(_)) = (letters.next(), letters.next()) else {
                continue;
            };
            words.push(Word {
                latin: is_latin(first),
                english: english && is_only_english(token),
                misspelled: touches(misspelled, |found| *found, &range),
                range,
            });
        }
        lines.push(words);
        start += line.len() + 1;
    }

    let latin = count(lines.iter().flatten().filter(|word| word.latin));
    let other = count(lines.iter().flatten().filter(|word| !word.latin));
    for words in lines {
        let line = count(words.iter().filter(|word| word.latin));
        let judged = if line.words < ENOUGH_WORDS {
            latin
        } else {
            line
        };
        let foreign = judged.words >= ENOUGH_WORDS && judged.is_foreign();
        skipped.extend(
            words
                .into_iter()
                .filter(|word| {
                    if word.latin {
                        foreign
                    } else {
                        (english_only || other.words >= ENOUGH_WORDS) && other.is_foreign()
                    }
                })
                .map(|word| word.range),
        );
    }
    skipped
}

fn count<'a>(words: impl Iterator<Item = &'a Word>) -> Count {
    let mut count = Count::default();
    for word in words {
        count.add(word);
    }
    count
}

fn touches<T>(sorted: &[T], ends: impl Fn(&T) -> (usize, usize), range: &Range<usize>) -> bool {
    let next = sorted.partition_point(|item| ends(item).1 <= range.start);
    sorted
        .get(next)
        .is_some_and(|item| ends(item).0 < range.end)
}

fn is_only_english(token: &str) -> bool {
    let word = token
        .trim_matches(|c: char| !c.is_alphanumeric())
        .replace('\u{2019}', "'")
        .to_lowercase();
    ONLY_ENGLISH.binary_search(&word.as_str()).is_ok()
}

const fn is_latin(c: char) -> bool {
    matches!(c, '\0'..='\u{24F}' | '\u{1E00}'..='\u{1EFF}')
}

fn tokens(line: &str, start: usize) -> impl Iterator<Item = (Range<usize>, &str)> {
    let mut at = 0;
    line.split(char::is_whitespace).filter_map(move |token| {
        let from = at;
        at += token.len();
        at += line
            .get(at..)
            .and_then(|rest| rest.chars().next())
            .map_or(0, char::len_utf8);
        (!token.is_empty()).then_some((start + from..start + from + token.len(), token))
    })
}

fn is_prose(token: &str) -> bool {
    !token.starts_with(['#', ':'])
        && !token.contains(['/', '\\', '@', '`', '_', '=', '<', '>', '{', '}'])
        && token.matches(':').count() < 2
        && !token.split_once('.').is_some_and(|(before, after)| {
            before.ends_with(char::is_alphanumeric) && after.starts_with(char::is_alphanumeric)
        })
}

fn code(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(open) = text
        .get(at..)
        .and_then(|rest| rest.find('`'))
        .map(|open| at + open)
    {
        let rest = text.get(open..).unwrap_or_default();
        let ticks = rest.len() - rest.trim_start_matches('`').len();
        let inside = open + ticks;
        let after = text.get(inside..).unwrap_or_default();
        let fence = rest.get(..ticks).unwrap_or_default();
        at = match after.find(fence) {
            Some(close) => inside + close + ticks,
            None if ticks >= 3 => text.len(),
            None => inside + after.find('\n').unwrap_or(after.len()),
        };
        found.push(open..at);
    }
    found
}

#[cfg(test)]
mod tests;
