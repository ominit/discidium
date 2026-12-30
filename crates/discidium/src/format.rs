use std::borrow::Cow;

use discidium_core::model::{ChannelId, MessageId, RoleId, Status, UserId};

use jiff::Timestamp;

use crate::clock::{Tag, Today};
use crate::markdown::Style;

pub fn lowercase(name: &str) -> Cow<'_, str> {
    if name
        .bytes()
        .all(|byte| byte.is_ascii() && !byte.is_ascii_uppercase())
    {
        Cow::Borrowed(name)
    } else {
        Cow::Owned(name.to_lowercase())
    }
}

pub const fn status_label(status: Status) -> &'static str {
    match status {
        Status::Online => "Online",
        Status::Idle => "Idle",
        Status::Dnd => "Do Not Disturb",
        Status::Invisible => "Invisible",
        Status::Offline => "Offline",
        Status::Unknown => "Status unavailable",
    }
}

pub fn message_link(url: &str) -> Option<(ChannelId, Option<MessageId>)> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let rest = rest
        .strip_prefix("discord.com/channels/")
        .or_else(|| rest.strip_prefix("canary.discord.com/channels/"))
        .or_else(|| rest.strip_prefix("ptb.discord.com/channels/"))
        .or_else(|| rest.strip_prefix("discordapp.com/channels/"))?;
    let mut parts = rest.split(['/', '?', '#']);
    let _guild = parts.next()?;
    let channel: ChannelId = parts.next()?.parse().ok()?;
    let message = parts.next().and_then(|id| id.parse().ok());
    Some((channel, message))
}

pub fn invite_code(input: &str) -> Option<String> {
    let input = input.trim();
    let rest = input
        .strip_prefix("https://")
        .or_else(|| input.strip_prefix("http://"))
        .unwrap_or(input);
    let rest = [
        "discord.gg/",
        "discord.com/invite/",
        "discordapp.com/invite/",
    ]
    .iter()
    .find_map(|prefix| rest.strip_prefix(prefix))
    .unwrap_or(rest);
    let code = rest.split(['/', '?', '#']).next()?;
    (!code.is_empty() && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .then(|| code.to_owned())
}

pub fn length(seconds: f64) -> String {
    let whole = std::time::Duration::try_from_secs_f64(seconds)
        .unwrap_or_default()
        .as_secs();
    let (hours, minutes, seconds) = (whole / 3600, whole / 60 % 60, whole % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

pub fn file_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} bytes");
    }
    let mut size = bytes;
    let mut tenths = 0;
    let mut unit = "bytes";
    for name in UNITS {
        if size < 1024 {
            break;
        }
        tenths = (size % 1024) * 10 / 1024;
        size /= 1024;
        unit = name;
    }
    format!("{size}.{tenths} {unit}")
}

pub fn initials(name: &str) -> String {
    let mut words = name.split_whitespace();
    let first = words.next().and_then(|word| word.chars().next());
    let second = words.next().and_then(|word| word.chars().next());
    match (first, second) {
        (Some(a), Some(b)) => format!("{a}{b}").to_uppercase(),
        (Some(a), None) => a.to_uppercase().collect(),
        (None, _) => "?".to_owned(),
    }
}

pub fn elapsed(since_ms: u64, now_ms: u64) -> String {
    let minutes = now_ms.saturating_sub(since_ms) / 60_000;
    match (minutes / 60, minutes) {
        (0, 0) => "less than a minute".to_owned(),
        (0, minutes) => format!("{minutes}m"),
        (hours, _) if hours < 24 => format!("{hours}h"),
        (hours, _) => format!("{}d", hours / 24),
    }
}

pub fn lasted(ms: u64) -> String {
    let minutes = (ms + 30_000) / 60_000;
    let hours = (minutes + 30) / 60;
    match (ms / 1_000, minutes, hours) {
        (0..45, ..) => "a few seconds".to_owned(),
        (_, 0..=1, _) => "a minute".to_owned(),
        (_, 2..45, _) => format!("{minutes} minutes"),
        (_, _, 0..=1) => "an hour".to_owned(),
        _ => format!("{hours} hours"),
    }
}

pub fn countdown(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

pub fn stopwatch(since_ms: u64, now_ms: u64) -> String {
    let seconds = now_ms.saturating_sub(since_ms) / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours == 0 {
        format!("{minutes}:{seconds:02}")
    } else {
        format!("{hours}:{minutes:02}:{seconds:02}")
    }
}

pub fn call_time(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours == 0 {
        format!("{minutes:02}:{seconds:02}")
    } else {
        format!("{hours}:{minutes:02}:{seconds:02}")
    }
}

pub fn ago(at_ms: u64, now_ms: u64) -> String {
    if now_ms.saturating_sub(at_ms) < 60_000 {
        return "now".to_owned();
    }
    format!("{} ago", elapsed(at_ms, now_ms))
}

pub fn masked(value: &str) -> String {
    let (hidden, shown) = value.find('@').map_or_else(
        || {
            let kept = value.chars().count().saturating_sub(4);
            let shown: String = value.chars().skip(kept).collect();
            (kept, shown)
        },
        |at| {
            let (name, domain) = value.split_at(at);
            (name.chars().count(), domain.to_owned())
        },
    );
    format!("{}{shown}", "*".repeat(hidden))
}

pub fn parse_timestamp_ms(text: &str) -> Option<u64> {
    let at: Timestamp = text.parse().ok()?;
    u64::try_from(at.as_millisecond()).ok()
}

pub enum Mentioned {
    Person(UserId),
    Role(RoleId),
}

pub struct Names<'a> {
    pub user: &'a dyn Fn(UserId) -> Option<String>,
    pub channel: &'a dyn Fn(ChannelId) -> Option<String>,
    pub role: &'a dyn Fn(RoleId) -> Option<String>,
    pub color: &'a dyn Fn(Mentioned) -> Option<u32>,
    pub avatar: &'a dyn Fn(UserId) -> Option<String>,
    pub today: Option<&'a Today>,
}

impl Names<'_> {
    pub fn none() -> Names<'static> {
        Names {
            user: &|_| None,
            channel: &|_| None,
            role: &|_| None,
            color: &|_| None,
            avatar: &|_| None,
            today: None,
        }
    }

    pub fn time(&self, inner: &str) -> Option<Tag> {
        self.today?.tag(inner.strip_prefix("t:")?)
    }

    pub fn person(inner: &str) -> Option<UserId> {
        inner
            .strip_prefix('@')?
            .trim_start_matches('!')
            .parse()
            .ok()
    }

    pub fn channel(inner: &str) -> Option<ChannelId> {
        inner.strip_prefix('#')?.parse().ok()
    }

    pub fn mention_style(&self, inner: &str) -> Style {
        if let Some(role) = inner.strip_prefix("@&") {
            return Style::Mention(
                role.parse()
                    .ok()
                    .and_then(|role| (self.color)(Mentioned::Role(role))),
            );
        }
        Self::person(inner).map_or(Style::Mention(None), |person| {
            Style::PersonMention((self.color)(Mentioned::Person(person)))
        })
    }

    pub fn mention(&self, inner: &str) -> Option<String> {
        if let Some(id) = inner.strip_prefix("@&") {
            let id: RoleId = id.parse().ok()?;
            return Some(format!(
                "@{}",
                (self.role)(id).unwrap_or_else(|| "unknown-role".to_owned())
            ));
        }
        if let Some(id) = Self::person(inner) {
            return Some(format!(
                "@{}",
                (self.user)(id).unwrap_or_else(|| "unknown-user".to_owned())
            ));
        }
        let id = Self::channel(inner)?;
        Some(format!(
            "#{}",
            (self.channel)(id).unwrap_or_else(|| "unknown-channel".to_owned())
        ))
    }
}

pub fn render_content(content: &str, names: &Names<'_>) -> String {
    let mut out = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(start) = rest.find('<') {
        let (before, tag) = rest.split_at(start);
        out.push_str(before);
        let Some(end) = tag.find('>') else {
            out.push_str(tag);
            return out;
        };
        let (inner, after) = tag.split_at(end);
        let inner = inner.get(1..).unwrap_or_default();
        let rendered = names
            .mention(inner)
            .or_else(|| names.time(inner).map(|tag| tag.text))
            .or_else(|| {
                crate::markdown::Emoji::parse(inner).map(|emoji| format!(":{}:", emoji.name))
            });
        match rendered {
            Some(rendered) => {
                out.push_str(&rendered);
                rest = after.get(1..).unwrap_or_default();
            }
            None => {
                out.push('<');
                rest = tag.get(1..).unwrap_or_default();
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests;
