use std::collections::BTreeMap;
use std::path::Path;

use discidium_core::model::UserId;

use super::*;
use crate::private_file;

const FILE: &str = "last-call.json";
const RECENT: Duration = Duration::from_mins(2);

pub(super) enum Calls {
    Pending(BTreeMap<UserId, LastCall>),
    Restarting(BTreeMap<UserId, LastCall>),
}

#[derive(Serialize, Deserialize)]
pub(super) struct LastCall {
    channel: ChannelId,
    started: Option<MessageId>,
    muted: bool,
    deafened: bool,
    left_ms: u64,
}

impl Calls {
    pub fn load(folder: Option<&Path>) -> Self {
        let calls = folder.and_then(Self::take).unwrap_or_default();
        Self::Pending(calls)
    }

    fn take(folder: &Path) -> Option<BTreeMap<UserId, LastCall>> {
        let file = folder.join(FILE);
        let saved = std::fs::read(&file).ok()?;
        if let Err(error) = std::fs::remove_file(&file) {
            warn!(%error, "could not forget the last calls");
            return None;
        }
        serde_json::from_slice(&saved).ok()
    }

    fn pending(&mut self) -> Option<&mut BTreeMap<UserId, LastCall>> {
        let Self::Pending(calls) = self else {
            return None;
        };
        if calls.is_empty() {
            return None;
        }
        calls.retain(|_, last| last.is_recent());
        (!calls.is_empty()).then_some(calls)
    }

    pub fn begin_restart(&mut self) {
        *self = Self::Restarting(BTreeMap::new());
    }

    pub fn save(&self, folder: Option<&Path>) {
        let (Self::Restarting(calls), Some(folder)) = (self, folder) else {
            return;
        };
        if calls.is_empty() {
            return;
        }
        let written = serde_json::to_vec(calls)
            .map_err(std::io::Error::other)
            .and_then(|calls| private_file::write(&folder.join(FILE), calls));
        if let Err(error) = written {
            warn!(%error, "could not remember the calls");
        }
    }
}

impl LastCall {
    fn is_recent(&self) -> bool {
        unix_ms()
            .checked_sub(self.left_ms)
            .is_some_and(|gone| Duration::from_millis(gone) <= RECENT)
    }

    fn can_be_joined(&self, cache: &Cache) -> Option<bool> {
        let channel = cache.channel(self.channel)?;
        if channel.kind.is_private() {
            let call = cache.call(self.channel)?;
            return Some(self.started.is_some() && call.message == self.started);
        }
        Some(cache.can_join(channel))
    }
}

impl State {
    pub(super) fn remember_call(&self) {
        let Calls::Restarting(calls) = &mut *self.stores.calls.borrow_mut() else {
            return;
        };
        let Some((client, call)) = self.call() else {
            return;
        };
        let cache = client.session.cache();
        let Some(account) = cache.me().map(|me| me.id) else {
            return;
        };
        let last = LastCall {
            channel: call.channel,
            started: cache.call(call.channel).and_then(|call| call.message),
            muted: self.settings.voice.muted,
            deafened: self.settings.voice.deafened,
            left_ms: unix_ms(),
        };
        drop(cache);
        calls.insert(account, last);
    }

    pub(super) fn parked_calls(&self) -> Vec<usize> {
        let mut saved = self.stores.calls.borrow_mut();
        let Some(calls) = saved.pending() else {
            return Vec::new();
        };
        self.windows
            .parked()
            .iter()
            .enumerate()
            .rev()
            .filter_map(|(index, account)| calls.contains_key(&account.user_id()?).then_some(index))
            .collect()
    }

    fn call_to_rejoin(&self) -> Option<LastCall> {
        let mut saved = self.stores.calls.borrow_mut();
        let calls = saved.pending()?;
        let client = self
            .client()
            .filter(|client| client.connection == ConnectionState::Connected)?;
        let cache = client.session.cache();
        let account = cache.me()?.id;
        let last = calls.get(&account)?;
        let answer = last.can_be_joined(&cache);
        drop(cache);
        if self.call().is_some() {
            calls.remove(&account);
            return None;
        }
        match answer {
            Some(open) => calls.remove(&account).filter(|_| open),
            None => {
                client.session.look_for_call(last.channel);
                None
            }
        }
    }

    pub(super) fn rejoin_call(&mut self) {
        if let Some(last) = self.call_to_rejoin() {
            self.settings.voice.muted = last.muted;
            self.settings.voice.deafened = last.deafened;
            self.refresh_audio();
            self.enter_voice(last.channel);
        }
    }
}
