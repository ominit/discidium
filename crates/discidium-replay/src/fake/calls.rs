use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::{FakeDiscord, Shared, now_iso};

const ENDED: &str = "2026-12-01T00:02:00.000000+00:00";

#[derive(Default)]
pub(super) struct Call {
    message: Value,
    rings: BTreeMap<String, String>,
    people: BTreeMap<String, Value>,
    participants: BTreeSet<String>,
}

fn event(name: &str, data: &Value) -> Value {
    json!({"op": 0, "t": name, "d": data})
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

impl Call {
    fn describe(&self, channel: &str) -> Value {
        json!({
            "channel_id": channel,
            "message_id": self.message.get("id"),
            "region": "nowhere",
            "ringing": self.rings.keys().collect::<Vec<_>>(),
            "ongoing_rings": self.rings,
        })
    }

    fn created(&self, channel: &str) -> Value {
        let mut data = self.describe(channel);
        if let Some(data) = data.as_object_mut() {
            data.insert(
                "voice_states".to_owned(),
                self.people.values().cloned().collect(),
            );
        }
        event("CALL_CREATE", &data)
    }

    fn updated(&self, channel: &str) -> Value {
        event("CALL_UPDATE", &self.describe(channel))
    }

    fn note(&mut self, ended: Option<&str>) {
        if let Some(message) = self.message.as_object_mut() {
            message.insert(
                "call".to_owned(),
                json!({ "participants": self.participants, "ended_timestamp": ended }),
            );
        }
    }
}

impl Shared {
    fn my_id(&self) -> String {
        self.me().get("id").map(text).unwrap_or_default()
    }

    pub(super) fn recipients(&self, channel: &str) -> Vec<String> {
        self.dispatches
            .iter()
            .find(|dispatch| dispatch.get("t").and_then(Value::as_str) == Some("READY"))
            .and_then(|ready| ready.pointer("/d/private_channels"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|known| known.get("id").and_then(Value::as_str) == Some(channel))
            .and_then(|known| known.get("recipient_ids")?.as_array())
            .into_iter()
            .flatten()
            .map(text)
            .collect()
    }

    pub(super) fn join_call(&self, channel: &str, state: &Value) -> Vec<Value> {
        let user = state.get("user_id").map(text).unwrap_or_default();
        let mut calls = Self::lock(&self.calls);
        let started = !calls.contains_key(channel);
        let call = calls.entry(channel.to_owned()).or_default();
        if started {
            let author = if user == self.my_id() {
                self.me()
            } else {
                self.user(&user)
            };
            call.message = json!({
                "id": self.next_snowflake().to_string(),
                "channel_id": channel,
                "author": author,
                "content": "",
                "timestamp": now_iso(),
                "type": 3,
            });
        }
        call.people.insert(user.clone(), state.clone());
        call.participants.insert(user.clone());
        call.note(None);
        let answered = call.rings.remove(&user).is_some();
        self.remember(&call.message);
        let mut events = vec![event("VOICE_STATE_UPDATE", state)];
        if started {
            events.push(event("MESSAGE_CREATE", &call.message));
            events.push(call.created(channel));
        } else {
            events.push(event("MESSAGE_UPDATE", &call.message));
        }
        if answered {
            events.push(call.updated(channel));
        }
        drop(calls);
        events
    }

    pub(super) fn leave_call(&self, channel: &str, user: &str) -> Vec<Value> {
        let mut calls = Self::lock(&self.calls);
        let Some(call) = calls.get_mut(channel) else {
            return Vec::new();
        };
        let Some(mut state) = call.people.remove(user) else {
            return Vec::new();
        };
        if let Some(state) = state.as_object_mut() {
            state.insert("channel_id".to_owned(), Value::Null);
        }
        let mut events = vec![event("VOICE_STATE_UPDATE", &state)];
        if call.people.is_empty()
            && let Some(mut call) = calls.remove(channel)
        {
            call.note(Some(ENDED));
            self.remember(&call.message);
            events.push(event("CALL_DELETE", &json!({ "channel_id": channel })));
            events.push(event("MESSAGE_UPDATE", &call.message));
        }
        drop(calls);
        events
    }

    pub(super) fn ongoing_calls(&self, only: Option<&str>) -> Vec<Value> {
        Self::lock(&self.calls)
            .iter()
            .filter(|(channel, _)| only.is_none_or(|only| only == *channel))
            .map(|(channel, call)| call.created(channel))
            .collect()
    }

    pub(super) fn ring(&self, channel: &str, from: &str, recipients: &Value) -> bool {
        let wanted: Vec<String> = recipients.as_array().map_or_else(
            || self.recipients(channel),
            |users| users.iter().map(text).collect(),
        );
        self.change_call(channel, |call| {
            for user in wanted {
                if !call.people.contains_key(&user) {
                    call.rings.insert(user, from.to_owned());
                }
            }
        })
    }

    pub(super) fn stop_ringing(&self, channel: &str, recipients: &Value) -> bool {
        let wanted: Vec<String> = recipients.as_array().map_or_else(
            || vec![self.my_id()],
            |users| users.iter().map(text).collect(),
        );
        self.change_call(channel, |call| {
            call.rings.retain(|user, _| !wanted.contains(user));
        })
    }

    pub(super) fn people_in_call(&self, channel: &Value) -> Vec<Value> {
        let calls = Self::lock(&self.calls);
        let call = channel.as_str().and_then(|channel| calls.get(channel));
        call.into_iter()
            .flat_map(|call| call.people.values().cloned())
            .collect()
    }

    fn change_call(&self, channel: &str, change: impl FnOnce(&mut Call)) -> bool {
        let mut calls = Self::lock(&self.calls);
        let Some(call) = calls.get_mut(channel) else {
            return false;
        };
        change(call);
        let updated = call.updated(channel);
        drop(calls);
        let _ = self.live.send(updated);
        true
    }

    pub(super) fn call_from(&self, user: &str, channel: &str, camera: bool) {
        self.announce(self.join_call(channel, &their_state(user, channel, camera)));
        self.ring(channel, user, &json!([self.my_id()]));
    }

    fn announce(&self, events: Vec<Value>) {
        for event in events {
            let _ = self.live.send(event);
        }
    }
}

fn their_state(user: &str, channel: &str, camera: bool) -> Value {
    json!({
        "guild_id": null, "channel_id": channel, "user_id": user,
        "session_id": format!("session-{user}"), "mute": false, "deaf": false,
        "self_mute": false, "self_deaf": false, "self_video": camera,
    })
}

impl FakeDiscord {
    pub fn call_from(&self, user: &str, channel: &str) {
        self.shared.call_from(user, channel, false);
    }

    pub fn video_call_from(&self, user: &str, channel: &str) {
        self.shared.call_from(user, channel, true);
    }

    pub fn join_call(&self, user: &str, channel: &str) {
        let events = self
            .shared
            .join_call(channel, &their_state(user, channel, false));
        self.shared.announce(events);
    }

    pub fn leave_call(&self, user: &str, channel: &str) {
        self.shared.announce(self.shared.leave_call(channel, user));
    }

    pub fn stop_ringing(&self, user: &str, channel: &str) {
        self.shared.stop_ringing(channel, &json!([user]));
    }
}
