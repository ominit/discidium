use discidium_core::Cache;
use discidium_core::model::{Application, Id, UserId};
use serde_json::Value;

const PLAYING: u64 = 0;
const STREAMING: u64 = 1;
const LISTENING: u64 = 2;
const WATCHING: u64 = 3;
const CUSTOM: u64 = 4;
const COMPETING: u64 = 5;
const SPOTIFY_ID: usize = 22;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doing {
    Playing,
    Streaming,
    Listening,
    Watching,
    Competing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Playing {
    pub name: String,
    pub detail: Option<String>,
    pub state: Option<String>,
    pub since_ms: Option<u64>,
    pub until_ms: Option<u64>,
    pub doing: Doing,
    pub image: Option<String>,
    pub game_icon: Option<Id<Application>>,
    pub on_spotify: bool,
    pub track: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StatusLine {
    Words(String),
    Song(String),
    Game { emoji: Option<String>, name: String },
}

impl StatusLine {
    pub fn label(&self) -> String {
        match self {
            Self::Words(words) => words.clone(),
            Self::Song(title) => format!("Listening to {title}"),
            Self::Game { emoji: None, name } => format!("Playing {name}"),
            Self::Game {
                emoji: Some(emoji),
                name,
            } => format!("{emoji} Playing {name}"),
        }
    }
}

impl Playing {
    pub fn game(game: &discidium_core::Game, since_ms: u64) -> Self {
        Self {
            name: game.name.clone(),
            detail: None,
            state: None,
            since_ms: Some(since_ms),
            until_ms: None,
            doing: Doing::Playing,
            image: None,
            game_icon: game
                .application_id
                .parse()
                .ok()
                .filter(|id: &Id<Application>| id.get() != 0),
            on_spotify: false,
            track: None,
        }
    }

    pub fn moves_at(&self, now_ms: u64) -> bool {
        self.since_ms.is_some() && self.until_ms.is_none_or(|until| now_ms < until)
    }
}

pub fn all_playing(cache: &Cache, user: UserId) -> Vec<Playing> {
    cache
        .presence(user)
        .iter()
        .flat_map(|presence| &presence.activities)
        .filter_map(played)
        .collect()
}

pub fn playing(cache: &Cache, user: UserId) -> Option<Playing> {
    cache.presence(user)?.activities.iter().find_map(played)
}

pub fn custom_status(cache: &Cache, user: UserId) -> Option<String> {
    custom(&cache.presence(user)?.activities).and_then(custom_line)
}

fn custom(activities: &[Value]) -> Option<&Value> {
    activities
        .iter()
        .find(|activity| kind(activity) == Some(CUSTOM))
}

fn words<'a>(activity: &'a Value, name: &str) -> Option<&'a str> {
    activity
        .get(name)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

fn played(activity: &Value) -> Option<Playing> {
    let doing = doing(activity)?;
    let on_spotify = doing == Doing::Listening && is_spotify(activity);
    let application = number(activity, "/application_id")
        .filter(|&id| id != 0)
        .map(Id::new);
    let image = ["/assets/large_image", "/assets/small_image"]
        .into_iter()
        .find_map(|field| picture(activity.pointer(field)?.as_str()?, application));
    Some(Playing {
        name: words(activity, "name")?.to_owned(),
        detail: words(activity, "details").map(str::to_owned),
        state: words(activity, "state").map(str::to_owned),
        since_ms: number(activity, "/timestamps/start"),
        until_ms: number(activity, "/timestamps/end"),
        doing,
        game_icon: application.filter(|_| doing == Doing::Playing),
        image,
        on_spotify,
        track: words(activity, "sync_id")
            .filter(|id| on_spotify && is_track(id))
            .map(|id| format!("https://open.spotify.com/track/{id}")),
    })
}

fn number(activity: &Value, pointer: &str) -> Option<u64> {
    let at = activity.pointer(pointer)?;
    at.as_u64().or_else(|| at.as_str()?.parse().ok())
}

fn is_spotify(activity: &Value) -> bool {
    ["/party/id", "/assets/large_image"]
        .into_iter()
        .filter_map(|pointer| activity.pointer(pointer)?.as_str())
        .any(|value| value.starts_with("spotify:"))
}

fn is_track(id: &str) -> bool {
    id.len() == SPOTIFY_ID && id.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn picture(asset: &str, application: Option<Id<Application>>) -> Option<String> {
    if let Some(path) = asset.strip_prefix("mp:") {
        return Some(format!("https://media.discordapp.net/{path}"));
    }
    if let Some(cover) = asset.strip_prefix("spotify:") {
        return Some(format!("https://i.scdn.co/image/{cover}"));
    }
    let application = application?;
    let asset = asset.parse::<std::num::NonZeroU64>().ok()?;
    Some(format!(
        "https://cdn.discordapp.com/app-assets/{application}/{asset}.png"
    ))
}

pub fn activity_line(cache: &Cache, user: UserId) -> Option<StatusLine> {
    summary(&cache.presence(user)?.activities)
}

pub(super) fn friend_line(cache: &Cache, user: UserId) -> Option<StatusLine> {
    let activities = &cache.presence(user)?.activities;
    let status = custom(activities).and_then(custom_line);
    let current = activities.iter().find_map(|activity| {
        if kind(activity) == Some(LISTENING)
            && let Some(title) = words(activity, "details")
        {
            return Some(StatusLine::Song(title.to_owned()));
        }
        line(activity)
    });
    let Some(mut current) = current else {
        return status.map(StatusLine::Words);
    };
    if let Some(status) = status {
        let (StatusLine::Words(text)
        | StatusLine::Song(text)
        | StatusLine::Game { name: text, .. }) = &mut current;
        text.push_str(" • ");
        text.push_str(&status);
    }
    Some(current)
}

fn summary(activities: &[Value]) -> Option<StatusLine> {
    let custom = custom(activities);
    let status = custom.and_then(custom_line);
    let doing = activities.iter().find_map(line);
    let has_text = custom.is_some_and(|custom| words(custom, "state").is_some());
    match (status, doing) {
        (Some(emoji), Some(doing)) if !has_text => Some(match doing {
            StatusLine::Game { name, .. } => StatusLine::Game {
                emoji: Some(emoji),
                name,
            },
            StatusLine::Words(words) | StatusLine::Song(words) => {
                StatusLine::Words(format!("{emoji} {words}"))
            }
        }),
        (status, doing) => status.map(StatusLine::Words).or(doing),
    }
}

fn doing(activity: &Value) -> Option<Doing> {
    Some(match kind(activity)? {
        PLAYING => Doing::Playing,
        STREAMING => Doing::Streaming,
        LISTENING => Doing::Listening,
        WATCHING => Doing::Watching,
        COMPETING => Doing::Competing,
        _ => return None,
    })
}

fn kind(activity: &Value) -> Option<u64> {
    activity.get("type")?.as_u64()
}

fn line(activity: &Value) -> Option<StatusLine> {
    let name = words(activity, "name");
    Some(StatusLine::Words(match doing(activity)? {
        Doing::Playing => {
            return Some(StatusLine::Game {
                emoji: None,
                name: name?.to_owned(),
            });
        }
        Doing::Streaming => format!("Streaming {}", words(activity, "details").or(name)?),
        Doing::Listening => format!("Listening to {}", name?),
        Doing::Watching => format!("Watching {}", name?),
        Doing::Competing => format!("Competing in {}", name?),
    }))
}

fn custom_line(activity: &Value) -> Option<String> {
    let emoji = activity
        .get("emoji")
        .filter(|emoji| emoji.get("id").is_none_or(Value::is_null))
        .and_then(|emoji| emoji.get("name"))
        .and_then(Value::as_str);
    match (emoji, words(activity, "state")) {
        (Some(emoji), Some(state)) => Some(format!("{emoji} {state}")),
        (Some(emoji), None) => Some(emoji.to_owned()),
        (None, state) => state.map(str::to_owned),
    }
}

#[cfg(test)]
mod tests;
