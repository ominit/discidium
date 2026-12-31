use std::borrow::Cow;

use discidium_core::Cache;
use discidium_core::model::Message;

use crate::clock::Today;
use crate::markdown;
use crate::snapshot::CacheNames;

const BODY_LIMIT: usize = 200;

pub(super) fn body(cache: &Cache, message: &Message, today: &Today) -> String {
    if !message.content.is_empty() {
        let guild = cache
            .channel(message.channel_id)
            .and_then(|channel| channel.guild_id);
        let names = CacheNames::new(cache, guild).with_times(today);
        let content = hide_spoilers(&message.content);
        let rendered = markdown::render_with(&content, &names.names());
        let text = single_line(&rendered.text);
        if !text.is_empty() {
            return text;
        }
    }
    summary(message)
}

fn hide_spoilers(content: &str) -> Cow<'_, str> {
    let Some((before, rest)) = content.split_once("||") else {
        return Cow::Borrowed(content);
    };
    let mut visible = before.to_owned();
    let mut parts = rest.split("||");
    while parts.next().is_some() {
        let Some(after) = parts.next() else {
            return Cow::Owned(format!("{before}••••"));
        };
        visible.push_str("••••");
        visible.push_str(after);
    }
    Cow::Owned(visible)
}

fn single_line(text: &str) -> String {
    let mut line = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if let Some((end, ch)) = line.char_indices().nth(BODY_LIMIT - 1)
        && end + ch.len_utf8() < line.len()
    {
        line.truncate(end);
        if ch != ' '
            && let Some((space, _)) = line.char_indices().rev().take(24).find(|&(_, c)| c == ' ')
        {
            line.truncate(space);
        }
        line.push('…');
    }
    line
}

fn summary(message: &Message) -> String {
    if message.is_voice() {
        return "Sent a voice message".to_owned();
    }
    match message.attachments.as_slice() {
        [file] if file.filename.starts_with("SPOILER_") => "Sent a spoiler attachment",
        [file] => match file
            .content_type
            .as_deref()
            .and_then(|mime| mime.split_once('/'))
        {
            Some(("image", "gif")) => "Sent a GIF",
            Some(("image", _)) => "Sent an image",
            Some(("video", _)) => "Sent a video",
            Some(("audio", _)) => "Sent an audio file",
            _ => "Sent an attachment",
        },
        [_, _, ..] => return format!("Sent {} attachments", message.attachments.len()),
        [] if message.poll.is_some() => "Started a poll",
        [] if !message.sticker_items.is_empty() => "Sent a sticker",
        [] if !message.message_snapshots.is_empty() => "Forwarded a message",
        [] => "Sent a message",
    }
    .to_owned()
}

#[cfg(test)]
mod tests;
