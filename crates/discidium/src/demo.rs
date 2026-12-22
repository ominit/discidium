use discidium_core::Cache;
use discidium_core::model::gateway::Event;
use discidium_core::model::{ChannelId, Message};
use discidium_replay::{Entry, Recording};
use serde_json::Value;
use serde_json::value::RawValue;

pub fn cache(recording: &Recording) -> Cache {
    let mut cache = Cache::default();
    for payload in recording.dispatches() {
        let (Some(name), Some(data)) = (
            payload.get("t").and_then(Value::as_str),
            payload
                .get("d")
                .and_then(|data| RawValue::from_string(data.to_string()).ok()),
        ) else {
            continue;
        };
        if let Ok(event) = Event::parse(name, &data) {
            cache.apply(&event);
        }
    }
    for entry in &recording.entries {
        let Entry::Http {
            method,
            path,
            status: 200,
            response,
            ..
        } = entry
        else {
            continue;
        };
        let Some(channel) = history_channel(method, path) else {
            continue;
        };
        if let Ok(messages) = serde_json::from_value::<Vec<Message>>(response.clone()) {
            cache.merge_history(channel, messages, true);
        }
    }
    cache
}

fn history_channel(method: &str, path: &str) -> Option<ChannelId> {
    if method != "GET" {
        return None;
    }
    let route = path.split('?').next()?;
    let mut segments = route.trim_start_matches('/').split('/');
    match (
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
    ) {
        (Some("channels"), Some(id), Some("messages"), None) => id.parse().ok(),
        _ => None,
    }
}
