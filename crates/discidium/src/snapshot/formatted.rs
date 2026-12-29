use super::*;

struct Key {
    channel: ChannelId,
    version: u64,
    today: Today,
    unread_from: Option<MessageId>,
    show_blocked: bool,
}

impl Key {
    fn matches(&self, focus: &Focus, version: u64, today: &Today) -> bool {
        Some(self.channel) == focus.channel
            && self.version == version
            && self.unread_from == focus.unread_from
            && self.show_blocked == focus.show_blocked
            && self.today.same_labels(today)
    }
}

#[derive(Default)]
pub struct Formatted {
    current: Option<Key>,
    previous: Option<(Key, Vec<MessageItem>)>,
}

impl Formatted {
    pub fn build(
        &mut self,
        cache: &Cache,
        focus: &Focus,
        now: Instant,
        today: &Today,
        shown: &mut Snapshot,
    ) -> Snapshot {
        let version = cache.version();
        let matches = |key: &Key| key.matches(focus, version, today);
        let mut rows = self
            .previous
            .take_if(|(key, _)| matches(key))
            .map(|(_, rows)| rows);
        if let (Some(key), Some(view)) = (self.current.take(), &mut shown.channel)
            && key.version == version
            && view.history_loaded
            && !view.messages.is_empty()
            && view.relative_times.is_empty()
            && !view.has_reply_age
            && !view.messages.iter().any(|row| row.poll.is_some())
        {
            if matches(&key) {
                rows = Some(std::mem::take(&mut view.messages));
            } else if Some(key.channel) != focus.channel {
                self.previous = Some((key, std::mem::take(&mut view.messages)));
            }
        }
        self.previous.take_if(|(key, _)| key.version != version);
        self.current = focus.channel.map(|channel| Key {
            channel,
            version,
            today: today.clone(),
            unread_from: focus.unread_from,
            show_blocked: focus.show_blocked,
        });
        assemble(cache, focus, now, today, rows)
    }
}

#[cfg(test)]
mod tests;
