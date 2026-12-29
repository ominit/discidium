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

fn subscription(guild: GuildId, channel: ChannelId, ranges: &Ranges) -> Map<String, Value> {
    let mut channels = Map::new();
    channels.insert(channel.to_string(), json!(ranges));
    let mut details = Map::new();
    details.insert("channels".to_owned(), Value::Object(channels));
    let mut subscriptions = Map::new();
    subscriptions.insert(guild.to_string(), Value::Object(details));
    subscriptions
}

impl Session {
    pub fn subscribe_members(&self, guild: GuildId, channel: ChannelId) {
        if self.kind() == AccountKind::Bot {
            self.request_members(guild);
            return;
        }
        self.shared.cache_mut().watch_member_channel(guild, channel);
        let first = vec![block(0)];
        let mut subscriptions = subscription(guild, channel, &first);
        if let Some(Value::Object(details)) = subscriptions.get_mut(&guild.to_string()) {
            for feature in ["typing", "activities", "threads"] {
                details.insert(feature.to_owned(), Value::Bool(true));
            }
        }
        *self.watched() = Some(Watched {
            guild,
            channel,
            sent: first.clone(),
            wanted: first,
            waiting: false,
        });
        self.send_subscriptions(subscriptions);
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
                    subscription(guild, channel, &watched.sent)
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

    fn send_subscriptions(&self, subscriptions: Map<String, Value>) {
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
