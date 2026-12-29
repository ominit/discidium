use std::collections::BTreeMap;
use std::sync::Mutex;

use serde_json::{Value, json};
use tokio::sync::OnceCell;

use super::Shared;
use crate::{FakeCamera, FakeVoice};

pub const PICTURE: (usize, usize) = (20, 11);
const SERVER: u64 = 7_001;
const STOP: u64 = 19;

pub struct Streams {
    voice: FakeVoice,
    publisher: OnceCell<FakeVoice>,
    live: Mutex<BTreeMap<String, FakeCamera>>,
    refusal: Mutex<Option<String>>,
}

impl Streams {
    pub async fn start() -> std::io::Result<Self> {
        Ok(Self {
            voice: FakeVoice::start().await?,
            publisher: OnceCell::new(),
            live: Mutex::default(),
            refusal: Mutex::default(),
        })
    }

    pub const fn voice(&self) -> &FakeVoice {
        &self.voice
    }

    pub fn refuse(&self, reason: Option<&str>) {
        *Shared::lock(&self.refusal) = reason.map(str::to_owned);
    }

    pub fn published_frames(&self, user: u64) -> usize {
        self.publisher
            .get()
            .map_or(0, |voice| voice.video_frames(user))
    }

    pub async fn create(&self, user: &Value, data: &Value) -> Vec<Value> {
        let Some(channel) = data["channel_id"].as_str() else {
            return Vec::new();
        };
        let Some(owner) = user["id"].as_str() else {
            return Vec::new();
        };
        let key = if let Some(guild) = data["guild_id"].as_str() {
            format!("guild:{guild}:{channel}:{owner}")
        } else {
            format!("call:{channel}:{owner}")
        };
        self.answer(18, &json!({"stream_key":key})).await
    }

    pub async fn answer(&self, op: u64, data: &Value) -> Vec<Value> {
        let key = data
            .get("stream_key")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let event = |name: &str, data: Value| json!({ "op": 0, "t": name, "d": data });
        let gone = |reason: &str| {
            event(
                "STREAM_DELETE",
                json!({ "stream_key": key, "reason": reason }),
            )
        };
        if op == STOP {
            Shared::lock(&self.live).remove(key);
            return vec![gone("user_requested")];
        }
        if let Some(reason) = Shared::lock(&self.refusal).as_deref() {
            return vec![gone(reason)];
        }
        let Some(owner) = key
            .rsplit(':')
            .next()
            .and_then(|owner| owner.parse::<u64>().ok())
        else {
            return vec![gone("parse_failed")];
        };
        let (voice, peer) = if op == 18 {
            let Ok(publisher) = self.publisher.get_or_try_init(FakeVoice::start).await else {
                return vec![gone("rtc_server_failed")];
            };
            (publisher, owner.wrapping_add(1))
        } else {
            (&self.voice, owner)
        };
        let screen = voice.camera(peer, SERVER - 1);
        if op != 18 {
            let (columns, rows) = PICTURE;
            screen.show(columns, rows);
        }
        Shared::lock(&self.live).insert(key.to_owned(), screen);
        vec![
            event(
                "STREAM_CREATE",
                json!({
                    "stream_key": key, "rtc_server_id": SERVER.to_string(),
                    "rtc_channel_id": (SERVER + 1).to_string(), "region": "local",
                    "viewer_ids": [], "paused": false,
                }),
            ),
            event(
                "STREAM_SERVER_UPDATE",
                json!({
                    "stream_key": key, "guild_id": null, "token": "stream",
                    "endpoint": voice.url(),
                }),
            ),
        ]
    }
}
