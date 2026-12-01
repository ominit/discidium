#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    Spoiler,
    Link,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rendered {
    pub text: String,
    pub styles: Vec<(usize, usize, Style)>,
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
    let mut out = Rendered::default();
    parse(input, &mut out);
    out
}

fn parse(input: &str, out: &mut Rendered) {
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
        if rest.starts_with("https://") || rest.starts_with("http://") {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            push_styled(out, rest.get(..end).unwrap_or_default(), Style::Link);
            rest = rest.get(end..).unwrap_or_default();
            continue;
        }
        if let Some((consumed, inner, style)) = wrapped(rest, out.text.chars().last()) {
            let start = out.text.len();
            parse(inner, out);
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
