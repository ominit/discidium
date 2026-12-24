use discidium_core::model::Message;

use super::*;
use crate::markdown::{Person, Style};

const THREAD_STARTER: u8 = 21;

enum Part<'a> {
    Person(&'a User),
    Text(&'a str),
}

pub(super) const fn is_system(kind: u8) -> bool {
    matches!(kind, 1..=12 | 18 | THREAD_STARTER)
}

pub(super) fn thread_start<'a>(cache: &'a Cache, message: &'a Message) -> Option<&'a Message> {
    if message.kind != THREAD_STARTER {
        return None;
    }
    message.referenced_message.as_deref().or_else(|| {
        let parent = cache.channel(message.channel_id)?.parent_id?;
        let original = cache.messages(parent)?.get(message.channel_id.cast())?;
        Some(&original.message)
    })
}

pub(super) fn line(
    cache: &Cache,
    guild: Option<GuildId>,
    message: &Message,
) -> Option<(SystemKind, Rendered)> {
    use Part::{Person, Text};

    let content = message.content.as_str();
    let author = Person(&message.author);
    let mentioned = message.mentions.first();
    let other = mentioned.map_or(Text("someone"), Person);
    let left = mentioned.is_none_or(|user| user.id == message.author.id);
    let (kind, parts) = match message.kind {
        1 => (
            SystemKind::Arrive,
            vec![author, Text(" added "), other, Text(" to the group.")],
        ),
        2 if left => (SystemKind::Leave, vec![author, Text(" left the group.")]),
        2 => (
            SystemKind::Leave,
            vec![author, Text(" removed "), other, Text(" from the group.")],
        ),
        3 => (SystemKind::Call, vec![author, Text(" started a call.")]),
        4 => (
            SystemKind::Edit,
            vec![author, Text(" changed the channel name: "), Text(content)],
        ),
        5 => (
            SystemKind::Edit,
            vec![author, Text(" changed the channel icon.")],
        ),
        6 => (
            SystemKind::Pin,
            vec![author, Text(" pinned a message to this channel.")],
        ),
        7 => (
            SystemKind::Arrive,
            match &message.actor {
                Some(actor) => vec![
                    Person(actor),
                    Text(" added "),
                    author,
                    Text(" to the server."),
                ],
                None => vec![author, Text(" joined the server.")],
            },
        ),
        8 => (
            SystemKind::Boost,
            vec![author, Text(" boosted the server.")],
        ),
        9..=11 => (
            SystemKind::Boost,
            vec![
                author,
                Text(" boosted the server, and it reached a new level."),
            ],
        ),
        12 => (
            SystemKind::Follow,
            vec![
                author,
                Text(" added "),
                Text(content),
                Text(" to this channel. Its updates will show up here."),
            ],
        ),
        18 => (
            SystemKind::Thread,
            vec![author, Text(" started a thread: "), Text(content)],
        ),
        THREAD_STARTER => (
            SystemKind::Thread,
            vec![Text(
                "The message this thread started from couldn't be loaded.",
            )],
        ),
        _ => return None,
    };
    Some((kind, rendered(cache, guild, &parts)))
}

fn rendered(cache: &Cache, guild: Option<GuildId>, parts: &[Part<'_>]) -> Rendered {
    let mut line = Rendered::default();
    for part in parts {
        match part {
            Part::Text(text) => line.text.push_str(text),
            Part::Person(user) => {
                let start = line.text.len();
                line.text.push_str(&person_name(cache, guild, user));
                let end = line.text.len();
                line.styles.push((start, end, Style::Bold));
                line.people.push(Person {
                    start,
                    end,
                    id: user.id,
                    avatar: None,
                });
            }
        }
    }
    line
}
