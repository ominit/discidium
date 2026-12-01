use crate::format::Names;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    Spoiler,
    Link,
    Mention,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rendered {
    pub text: String,
    pub styles: Vec<(usize, usize, Style)>,
    pub emojis: Vec<(usize, usize, Emoji)>,
}

impl Rendered {
    pub fn only_emoji(&self) -> bool {
        if self.emojis.is_empty() || self.emojis.len() > JUMBO_LIMIT {
            return false;
        }
        let mut rest = self.text.clone();
        for &(start, end, _) in self.emojis.iter().rev() {
            rest.replace_range(start..end, "");
        }
        rest.trim().is_empty()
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
        Self::url_for(self.id)
    }

    pub fn url_for(id: u64) -> String {
        format!("https://cdn.discordapp.com/emojis/{id}.png?size=48")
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
    parse(input, &mut out, names);
    out
}

fn parse(input: &str, out: &mut Rendered, names: &Names<'_>) {
    let mut rest = input;
    while let Some(ch) = rest.chars().next() {
        if let Some((consumed, code)) = code_block(rest) {
            push_styled(out, code, Style::Code);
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
                push_styled(out, &mention, Style::Mention);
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
        if rest.starts_with("https://") || rest.starts_with("http://") {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            push_styled(out, rest.get(..end).unwrap_or_default(), Style::Link);
            rest = rest.get(end..).unwrap_or_default();
            continue;
        }
        if let Some((consumed, inner, style)) = wrapped(rest, out.text.chars().last()) {
            let start = out.text.len();
            parse(inner, out, names);

            out.styles.push((start, out.text.len(), style));
            rest = rest.get(consumed..).unwrap_or_default();
            continue;
        }
        out.text.push(ch);
        rest = rest.get(ch.len_utf8()..).unwrap_or_default();
    }
}

fn push_styled(out: &mut Rendered, text: &str, style: Style) {
    let start = out.text.len();
    out.text.push_str(text);
    out.styles.push((start, out.text.len(), style));
}

fn code_block(rest: &str) -> Option<(usize, &str)> {
    let after = rest.strip_prefix("```")?;
    let end = after.find("```")?;
    let body = after.get(..end)?;
    let body = match body.split_once('\n') {
        Some((language, code))
            if !language.is_empty() && !language.contains(char::is_whitespace) =>
        {
            code
        }
        Some(_) | None => body,
    };
    Some((end + 6, body.trim_end_matches('\n')))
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
