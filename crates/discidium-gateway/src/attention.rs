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
    pub in_call: watch::Receiver<bool>,
    pub launch_id: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reasons {
    pub focused: bool,
    pub in_call: bool,
}

impl Reasons {
    pub const fn active(self) -> bool {
        self.focused || self.in_call
    }

    fn names(self) -> Vec<String> {
        [
            (self.focused, "foregrounded"),
            (self.in_call, "rtc_connected"),
        ]
        .into_iter()
        .filter(|(applies, _)| *applies)
        .map(|(_, name)| name.to_owned())
        .collect()
    }
}

impl AttentionFeed {
    pub fn reasons(&self) -> Reasons {
        Reasons {
            focused: self.updates.borrow().active,
            in_call: *self.in_call.borrow(),
        }
    }

    pub async fn changed(&mut self) {
        tokio::select! {
            () = next(&mut self.updates) => {}
            () = next(&mut self.in_call) => {}
        }
    }
}

async fn next<T: Send + Sync>(feed: &mut watch::Receiver<T>) {
    if feed.changed().await.is_err() {
        std::future::pending().await
    }
}

pub struct Activity {
    current: Reasons,
    upcoming: Option<Reasons>,
}

impl Activity {
    pub const fn new(reasons: Reasons) -> Self {
        Self {
            current: reasons,
            upcoming: None,
        }
    }

    pub const fn change(&mut self, reasons: Reasons) -> bool {
        let woke = reasons.active() && !self.current.active();
        self.current.focused |= reasons.focused;
        self.current.in_call |= reasons.in_call;
        self.upcoming = Some(reasons);
        woke
    }

    pub fn heartbeat(&mut self, seq: u64) -> QosHeartbeat {
        let reasons = self.current;
        self.current = self.upcoming.take().unwrap_or(reasons);
        QosHeartbeat {
            seq,
            qos: Qos {
                active: reasons.active(),
                ver: HEARTBEAT_VERSION,
                reasons: reasons.names(),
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
