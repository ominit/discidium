use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use discidium_model::gateway::{Qos, QosHeartbeat};
use tokio::sync::watch;

const HEARTBEAT_VERSION: u8 = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppSession {
    pub id: String,
    pub started_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attention {
    pub active: bool,
    pub session: Option<AppSession>,
}

#[derive(Clone)]
pub struct AttentionFeed {
    pub updates: watch::Receiver<Attention>,
    pub launch_id: String,
}

pub struct Activity {
    current: bool,
    upcoming: Option<bool>,
}

impl Activity {
    pub const fn new(active: bool) -> Self {
        Self {
            current: active,
            upcoming: None,
        }
    }

    pub const fn change(&mut self, active: bool) -> bool {
        let woke = active && !self.current;
        self.current |= active;
        self.upcoming = Some(active);
        woke
    }

    pub fn heartbeat(&mut self, seq: u64) -> QosHeartbeat {
        let active = self.current;
        self.current = self.upcoming.take().unwrap_or(active);
        QosHeartbeat {
            seq,
            qos: Qos {
                active,
                ver: HEARTBEAT_VERSION,
                reasons: if active {
                    vec!["foregrounded".to_owned()]
                } else {
                    Vec::new()
                },
            },
        }
    }
}

pub fn qos_token(active: bool, derived: Option<&str>) -> String {
    let mut bytes: Vec<u8> = if active {
        vec![0x0a, 2, 0x08, 1]
    } else {
        vec![0x0a, 0]
    };
    if let Some(derived) = derived.and_then(|token| STANDARD.decode(token).ok()) {
        bytes.push(0x12);
        let mut length = derived.len();
        while length >= 0x80 {
            bytes.push(u8::try_from(length & 0x7f).unwrap_or_default() | 0x80);
            length >>= 7;
        }
        bytes.push(u8::try_from(length).unwrap_or_default());
        bytes.extend(derived);
    }
    STANDARD.encode(bytes)
}

#[cfg(test)]
mod tests;
