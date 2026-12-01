use discidium_core::model::{ChannelId, UserId};
use jiff::{Timestamp, ZonedDateTime};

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

pub fn time_label(unix_ms: u64, now: &ZonedDateTime) -> String {
    let Some(at) = i64::try_from(unix_ms)
        .ok()
        .and_then(|ms| Timestamp::from_millisecond(ms).ok())
        .map(|at| at.to_zoned_datetime(now.time_zone().clone()))
    else {
        return String::new();
    };
    let clock = at.strftime("%H:%M");
    if at.date() == now.date() {
        format!("Today at {clock}")
    } else if now
        .date()
        .yesterday()
        .is_ok_and(|yesterday| yesterday == at.date())
    {
        format!("Yesterday at {clock}")
    } else {
        at.strftime("%Y-%m-%d %H:%M").to_string()
    }
}

pub fn day_label(unix_ms: u64, now: &ZonedDateTime) -> String {
    i64::try_from(unix_ms)
        .ok()
        .and_then(|ms| Timestamp::from_millisecond(ms).ok())
        .map(|at| {
            at.to_zoned_datetime(now.time_zone().clone())
                .strftime("%B %-d, %Y")
                .to_string()
        })
        .unwrap_or_default()
}

pub fn parse_timestamp_ms(text: &str) -> Option<u64> {
    let at: Timestamp = text.parse().ok()?;
    u64::try_from(at.as_millisecond()).ok()
}

pub fn render_content(
    content: &str,
    user: impl Fn(UserId) -> Option<String>,
    channel: impl Fn(ChannelId) -> Option<String>,
) -> String {
    render(content, &user, &channel, false)
}

pub fn render_mentions(
    content: &str,
    user: impl Fn(UserId) -> Option<String>,
    channel: impl Fn(ChannelId) -> Option<String>,
) -> String {
    render(content, &user, &channel, true)
}

fn render(
    content: &str,
    user: &impl Fn(UserId) -> Option<String>,
    channel: &impl Fn(ChannelId) -> Option<String>,
    keep_emoji: bool,
) -> String {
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
        match render_tag(inner, user, channel, keep_emoji) {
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

fn render_tag(
    inner: &str,
    user: &impl Fn(UserId) -> Option<String>,
    channel: &impl Fn(ChannelId) -> Option<String>,
    keep_emoji: bool,
) -> Option<String> {
    if let Some(id) = inner.strip_prefix("@&") {
        id.parse::<u64>().ok()?;
        return Some("@role".to_owned());
    }
    if let Some(id) = inner.strip_prefix('@') {
        let id: UserId = id.trim_start_matches('!').parse().ok()?;
        return Some(format!(
            "@{}",
            user(id).unwrap_or_else(|| "unknown-user".to_owned())
        ));
    }
    if let Some(id) = inner.strip_prefix('#') {
        let id: ChannelId = id.parse().ok()?;
        return Some(format!(
            "#{}",
            channel(id).unwrap_or_else(|| "unknown-channel".to_owned())
        ));
    }
    let emoji = crate::markdown::Emoji::parse(inner)?;
    Some(if keep_emoji {
        format!("<{inner}>")
    } else {
        format!(":{}:", emoji.name)
    })
}

#[cfg(test)]
mod tests;
