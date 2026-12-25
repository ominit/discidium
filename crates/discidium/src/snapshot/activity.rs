use discidium_core::Cache;
use discidium_core::model::UserId;
use serde_json::Value;

const PLAYING: u64 = 0;
const STREAMING: u64 = 1;
const LISTENING: u64 = 2;
const WATCHING: u64 = 3;
const CUSTOM: u64 = 4;
const COMPETING: u64 = 5;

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
    pub doing: Doing,
    pub image: Option<String>,
}

impl Playing {
    pub const fn game(name: String, since_ms: u64) -> Self {
        Self {
            name,
            detail: None,
            state: None,
            since_ms: Some(since_ms),
            doing: Doing::Playing,
            image: None,
        }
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
    cache
        .presence(user)?
        .activities
        .iter()
        .find(|activity| kind(activity) == Some(CUSTOM))
        .and_then(line)
}

fn words<'a>(activity: &'a Value, name: &str) -> Option<&'a str> {
    activity
        .get(name)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

fn played(activity: &Value) -> Option<Playing> {
    Some(Playing {
        name: words(activity, "name")?.to_owned(),
        detail: words(activity, "details").map(str::to_owned),
        state: words(activity, "state").map(str::to_owned),
        since_ms: activity
            .pointer("/timestamps/start")
            .and_then(|start| start.as_u64().or_else(|| start.as_str()?.parse().ok())),
        doing: doing(activity)?,
        image: picture(activity),
    })
}

fn picture(activity: &Value) -> Option<String> {
    let asset = activity
        .pointer("/assets/large_image")
        .and_then(Value::as_str)?;
    if let Some(path) = asset.strip_prefix("mp:") {
        return Some(format!("https://media.discordapp.net/{path}"));
    }
    if let Some(cover) = asset.strip_prefix("spotify:") {
        return Some(format!("https://i.scdn.co/image/{cover}"));
    }
    let application = words(activity, "application_id")?;
    asset
        .bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| format!("https://cdn.discordapp.com/app-assets/{application}/{asset}.png"))
}

pub fn activity_line(cache: &Cache, user: UserId) -> Option<String> {
    custom_status(cache, user).or_else(|| cache.presence(user)?.activities.iter().find_map(line))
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

fn line(activity: &Value) -> Option<String> {
    let text = |name: &str| words(activity, name);
    match kind(activity)? {
        PLAYING => Some(format!("Playing {}", text("name")?)),
        STREAMING => Some(format!(
            "Streaming {}",
            text("details").or_else(|| text("name"))?
        )),
        LISTENING => Some(format!("Listening to {}", text("name")?)),
        WATCHING => Some(format!("Watching {}", text("name")?)),
        COMPETING => Some(format!("Competing in {}", text("name")?)),
        CUSTOM => {
            let emoji = activity
                .get("emoji")
                .filter(|emoji| emoji.get("id").is_none_or(Value::is_null))
                .and_then(|emoji| emoji.get("name"))
                .and_then(Value::as_str);
            match (emoji, text("state")) {
                (Some(emoji), Some(state)) => Some(format!("{emoji} {state}")),
                (Some(emoji), None) => Some(emoji.to_owned()),
                (None, state) => state.map(str::to_owned),
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
