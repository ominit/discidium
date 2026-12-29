use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use discidium_model::traffic::{Tap, Traffic};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::warn;

const SECRET_KEYS: &[&str] = &[
    "email",
    "encrypted_user_payload",
    "installation",
    "installation_id",
    "mfa_ticket",
    "password",
    "phone",
    "ticket",
    "upload_url",
];
const PLAYED_FOR_MS: u64 = (47 * 60 + 12) * 1000;
const HEARD_FOR_MS: u64 = 72_000;
const REDACTED: &str = "<redacted>";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Entry {
    GatewayConnected {
        url: String,
    },
    GatewayReceived {
        payload: Value,
    },
    GatewaySent {
        payload: Value,
    },
    Http {
        method: String,
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        request: Option<Value>,
        status: u16,
        response: Value,
    },
}

impl Entry {
    fn from_traffic(traffic: Traffic<'_>) -> Self {
        let parse = |text: &str| {
            serde_json::from_str(text).unwrap_or_else(|_not_json| Value::String(text.to_owned()))
        };
        match traffic {
            Traffic::GatewayConnected { url } => Self::GatewayConnected {
                url: url.split('?').next().unwrap_or_default().to_owned(),
            },
            Traffic::GatewayReceived(text) => Self::GatewayReceived {
                payload: parse(text),
            },
            Traffic::GatewaySent(text) => Self::GatewaySent {
                payload: parse(text),
            },
            Traffic::Http {
                method,
                path,
                request_body,
                status,
                response_body,
            } => Self::Http {
                method: method.to_owned(),
                path: path.to_owned(),
                request: request_body.map(parse),
                status,
                response: if response_body.is_empty() {
                    Value::Null
                } else {
                    parse(response_body)
                },
            },
        }
    }

    fn redact(&mut self) {
        match self {
            Self::GatewayConnected { .. } => {}
            Self::GatewayReceived { payload } | Self::GatewaySent { payload } => redact(payload),
            Self::Http {
                request, response, ..
            } => {
                if let Some(request) = request {
                    redact(request);
                }
                redact(response);
            }
        }
    }
}

pub fn redact(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, value) in map.iter_mut() {
                if (key.ends_with("token") || SECRET_KEYS.contains(&key.as_str()))
                    && !value.is_null()
                {
                    *value = Value::String(REDACTED.to_owned());
                } else {
                    redact(value);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(redact),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

pub struct Recorder {
    out: Mutex<BufWriter<File>>,
}

impl Recorder {
    pub fn create(path: &Path) -> std::io::Result<Self> {
        Ok(Self {
            out: Mutex::new(BufWriter::new(File::create(path)?)),
        })
    }
}

impl Tap for Recorder {
    fn record(&self, traffic: Traffic<'_>) {
        let mut entry = Entry::from_traffic(traffic);
        entry.redact();
        let line = match serde_json::to_string(&entry) {
            Ok(line) => line,
            Err(error) => {
                warn!(%error, "could not record traffic");
                return;
            }
        };
        let mut out = self.out.lock().unwrap_or_else(PoisonError::into_inner);
        if let Err(error) = writeln!(out, "{line}").and_then(|()| out.flush()) {
            warn!(%error, "could not write the recording");
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recording {
    pub entries: Vec<Entry>,
}

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("line {line}: {source}")]
    Parse {
        line: usize,
        source: serde_json::Error,
    },
}

fn start_activities_at(presence: &mut Value, now: u64) {
    let activities = presence.get_mut("activities").and_then(Value::as_array_mut);
    for activity in activities.into_iter().flatten() {
        let at = |pointer: &str| activity.pointer(pointer).and_then(Value::as_u64);
        let start = at("/timestamps/start");
        let length = at("/timestamps/end")
            .zip(start)
            .map(|(end, start)| end.saturating_sub(start));
        let played = length.map_or(PLAYED_FOR_MS, |_| HEARD_FOR_MS);
        let began = now.saturating_sub(played);
        if let Some(start) = activity.pointer_mut("/timestamps/start") {
            *start = began.into();
        }
        if let Some(length) = length
            && let Some(end) = activity.pointer_mut("/timestamps/end")
        {
            *end = (began + length).into();
        }
    }
}

impl Recording {
    pub fn demo() -> Self {
        let mut demo = Self::parse(include_str!("../fixtures/demo.jsonl")).unwrap_or_default();
        demo.start_activities_now();
        demo
    }

    fn start_activities_now(&mut self) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs() * 1000);
        for entry in &mut self.entries {
            let Entry::GatewayReceived { payload } = entry else {
                continue;
            };
            let friends = payload
                .pointer_mut("/d/merged_presences/friends")
                .and_then(Value::as_array_mut);
            for friend in friends.into_iter().flatten() {
                start_activities_at(friend, now);
            }
            let ops = payload.pointer_mut("/d/ops").and_then(Value::as_array_mut);
            for op in ops.into_iter().flatten() {
                let items = op.get_mut("items").and_then(Value::as_array_mut);
                for item in items.into_iter().flatten() {
                    if let Some(presence) = item.pointer_mut("/member/presence") {
                        start_activities_at(presence, now);
                    }
                }
            }
        }
    }

    pub fn parse(text: &str) -> Result<Self, LoadError> {
        Self::from_lines(text.lines().map(|line| Ok(line.to_owned())))
    }

    pub fn load(path: &Path) -> Result<Self, LoadError> {
        Self::from_lines(BufReader::new(File::open(path)?).lines())
    }

    fn from_lines(lines: impl Iterator<Item = std::io::Result<String>>) -> Result<Self, LoadError> {
        let mut entries = Vec::new();
        for (index, line) in lines.enumerate() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            entries.push(
                serde_json::from_str(&line).map_err(|source| LoadError::Parse {
                    line: index + 1,
                    source,
                })?,
            );
        }
        Ok(Self { entries })
    }

    pub fn dispatches(&self) -> impl Iterator<Item = &Value> {
        self.entries.iter().filter_map(|entry| match entry {
            Entry::GatewayReceived { payload } if payload["op"] == 0 => Some(payload),
            Entry::GatewayReceived { .. }
            | Entry::GatewayConnected { .. }
            | Entry::GatewaySent { .. }
            | Entry::Http { .. } => None,
        })
    }
}

#[cfg(test)]
mod tests;
