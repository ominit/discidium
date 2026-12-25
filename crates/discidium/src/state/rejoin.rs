use std::path::Path;

use discidium_core::model::UserId;

use super::*;
use crate::private_file;

const FILE: &str = "last-call.json";
const RECENT: Duration = Duration::from_mins(2);

#[derive(Serialize, Deserialize)]
pub(super) struct LastCall {
    account: UserId,
    channel: ChannelId,
    started: Option<MessageId>,
    left_ms: u64,
}

impl LastCall {
    pub fn take(folder: &Path) -> Option<Self> {
        let file = folder.join(FILE);
        let saved = std::fs::read(&file).ok()?;
        if let Err(error) = std::fs::remove_file(&file) {
            warn!(%error, "could not forget the last call");
            return None;
        }
        let last: Self = serde_json::from_slice(&saved).ok()?;
        last.is_recent().then_some(last)
    }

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
        let Some(folder) = &self.backend.data_dir else {
            return;
        };
        let Some((client, call)) = self.call().filter(|_| self.updating.restarting) else {
            return;
        };
        let cache = client.session.cache();
        let Some(me) = cache.me() else {
            return;
        };
        let last = LastCall {
            account: me.id,
            channel: call.channel,
            started: cache.call(call.channel).and_then(|call| call.message),
            left_ms: unix_ms(),
        };
        drop(cache);
        let written = serde_json::to_vec(&last)
            .map_err(std::io::Error::other)
            .and_then(|last| private_file::write(&folder.join(FILE), last));
        if let Err(error) = written {
            warn!(%error, "could not remember the call");
        }
    }

    pub(super) fn rejoin_call(&mut self) {
        let Some(last) = &self.last_call else {
            return;
        };
        if !last.is_recent() || self.call().is_some() {
            self.last_call = None;
            return;
        }
        let Some(client) = self
            .client()
            .filter(|client| client.connection == ConnectionState::Connected)
        else {
            return;
        };
        let cache = client.session.cache();
        if cache.me().is_none_or(|me| me.id != last.account) {
            return;
        }
        let answer = last.can_be_joined(&cache);
        drop(cache);
        let channel = last.channel;
        match answer {
            Some(open) => {
                self.last_call = None;
                if open {
                    self.enter_voice(channel);
                }
            }
            None => client.session.look_for_call(channel),
        }
    }
}
