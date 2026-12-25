use discidium_core::model::Message;

use super::*;
use crate::markdown::{Person, Style};

const THREAD_STARTER: u8 = 21;
const POLL_RESULT: u8 = 46;

pub(super) enum Part<'a> {
    Person(&'a User),
    Text(&'a str),
    Owned(String),
}

pub(super) const fn is_system(kind: u8) -> bool {
    matches!(kind, 1..=12 | 18 | THREAD_STARTER | POLL_RESULT)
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
    let result = poll_result(message);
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
        calls::CALL => calls::parts(cache, message),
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
        POLL_RESULT => (
            SystemKind::Poll,
            vec![author, Text("'s poll has ended"), Text(&result)],
        ),
        _ => return None,
    };
    Some((kind, rendered(cache, guild, &parts)))
}

fn poll_result(message: &Message) -> String {
    let fields = message.embeds.first().and_then(|embed| embed.get("fields"));
    let field = |name: &str| {
        let mut fields = fields.and_then(serde_json::Value::as_array)?.iter();
        fields
            .find(|field| field.get("name").and_then(serde_json::Value::as_str) == Some(name))?
            .get("value")?
            .as_str()
    };
    let count = |name: &str| field(name).and_then(|count| count.parse::<u64>().ok());
    let Some(question) = field("poll_question_text") else {
        return ".".to_owned();
    };
    let answer = match (
        field("victor_answer_emoji_name"),
        field("victor_answer_text"),
    ) {
        (Some(emoji), Some(text)) if field("victor_answer_emoji_id").is_none() => {
            Some(format!("{emoji} {text}"))
        }
        (_, Some(text)) => Some(text.to_owned()),
        (emoji, None) => emoji.map(str::to_owned),
    };
    let (votes, total) = (count("victor_answer_votes"), count("total_votes"));
    let share = votes.unwrap_or_default() * 100 / total.unwrap_or_default().max(1);
    match (answer, total) {
        (Some(answer), _) => format!(": {question} The winner is {answer} with {share}%."),
        (None, Some(1..)) => format!(": {question} It was a tie."),
        (None, _) => format!(": {question} Nobody voted."),
    }
}

fn rendered(cache: &Cache, guild: Option<GuildId>, parts: &[Part<'_>]) -> Rendered {
    let mut line = Rendered::default();
    for part in parts {
        match part {
            Part::Text(text) => line.text.push_str(text),
            Part::Owned(text) => line.text.push_str(text),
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
