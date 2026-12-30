use std::ops::Range;
use std::time::Duration;

use serde_json::{Map, Value, json};

use super::*;

const BLOCK: usize = 100;
const PACE: Duration = Duration::from_millis(200);

type Ranges = Vec<[usize; 2]>;

pub(super) struct Watched {
    guild: GuildId,
    channel: ChannelId,
    sent: Ranges,
    wanted: Ranges,
    waiting: bool,
}

fn block(start: usize) -> [usize; 2] {
    [start, start + BLOCK - 1]
}

fn ranges(rows: &Range<usize>) -> Ranges {
    let margin = rows.len().div_ceil(2);
    let first = rows.start.saturating_sub(margin) / BLOCK * BLOCK;
    let blocks = (first..=rows.end + margin).step_by(BLOCK).map(block);
    if first == 0 {
        blocks.collect()
    } else {
        std::iter::once(block(0)).chain(blocks).collect()
    }
}

fn channels(channel: ChannelId, ranges: &Ranges) -> Value {
    json!({(channel.to_string()): ranges})
}

impl Session {
    pub fn subscribe_members(&self, guild: GuildId, channel: ChannelId) {
        if self.kind() == AccountKind::Bot {
            self.request_members(guild);
            return;
        }
        let (thread, previous) = self.shared.cache_mut().watch_member_channel(guild, channel);
        let mut details: Map<String, Value> = ["typing", "activities", "threads"]
            .into_iter()
            .map(|key| (key.to_owned(), Value::Bool(true)))
            .collect();
        let mut subscriptions = Map::new();
        if let Some(old) = previous {
            if old != guild {
                subscriptions.insert(old.to_string(), json!({"thread_member_lists": []}));
            } else if !thread {
                details.insert("thread_member_lists".to_owned(), json!([]));
            }
        }
        *self.watched() = if thread {
            details.insert("channels".to_owned(), json!({}));
            details.insert("thread_member_lists".to_owned(), json!([channel]));
            None
        } else {
            let first = vec![block(0)];
            details.insert("channels".to_owned(), channels(channel, &first));
            Some(Watched {
                guild,
                channel,
                sent: first.clone(),
                wanted: first,
                waiting: false,
            })
        };
        subscriptions.insert(guild.to_string(), Value::Object(details));
        self.send_subscriptions(Value::Object(subscriptions));
    }

    pub fn stop_watching_thread(&self) {
        let previous = self.shared.cache_mut().stop_watching_thread();
        if let Some(guild) = previous {
            self.send_subscriptions(json!({(guild.to_string()): {"thread_member_lists": []}}));
        }
    }

    pub fn show_members(&self, guild: GuildId, channel: ChannelId, rows: &Range<usize>) {
        let changed = self.with_watched(guild, channel, |watched| {
            watched.wanted = ranges(rows);
            let changed = !watched.waiting && watched.wanted != watched.sent;
            watched.waiting |= changed;
            changed
        });
        if changed != Some(true) {
            return;
        }
        let session = self.clone();
        self.runtime.spawn(async move {
            tokio::time::sleep(PACE).await;
            let subscriptions = session.with_watched(guild, channel, |watched| {
                let due = std::mem::take(&mut watched.waiting) && watched.wanted != watched.sent;
                due.then(|| {
                    watched.sent.clone_from(&watched.wanted);
                    json!({(guild.to_string()): {"channels": channels(channel, &watched.sent)}})
                })
            });
            if let Some(subscriptions) = subscriptions.flatten() {
                session.send_subscriptions(subscriptions);
            }
        });
    }

    fn with_watched<T>(
        &self,
        guild: GuildId,
        channel: ChannelId,
        act: impl FnOnce(&mut Watched) -> T,
    ) -> Option<T> {
        self.watched()
            .as_mut()
            .filter(|watched| watched.guild == guild && watched.channel == channel)
            .map(act)
    }

    fn send_subscriptions(&self, subscriptions: Value) {
        let command = Command::Raw {
            op: 37,
            d: json!({ "subscriptions": subscriptions }),
        };
        if let Err(error) = self.send_command(command) {
            debug!(%error, "member list subscription not sent");
        }
    }

    fn watched(&self) -> std::sync::MutexGuard<'_, Option<Watched>> {
        self.shared
            .watched
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests;
