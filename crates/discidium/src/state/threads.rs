use super::*;
use crate::snapshot::Person;

pub struct Thread {
    pub id: ChannelId,
    pub name: String,
    pub starter: Option<Person>,
    pub active_ms: u64,
}

pub struct ThreadList {
    pub parent: ChannelId,
    pub channel: String,
    pub rows: Vec<Thread>,
    pub all: bool,
    over_channel: bool,
    over_list: bool,
}

impl ThreadList {
    fn load(&mut self, cache: &Cache) -> bool {
        let Some(channel) = cache.channel(self.parent) else {
            return false;
        };
        self.channel = cache.channel_label(channel);
        self.rows = cache
            .active_threads(channel)
            .into_iter()
            .filter(|thread| history::can_visit(cache, thread.id))
            .take(if self.all { usize::MAX } else { 3 })
            .map(|thread| Thread {
                id: thread.id,
                name: cache.channel_label(thread),
                starter: thread
                    .owner_id
                    .and_then(|id| cache.user(id))
                    .map(Person::new),
                active_ms: cache.thread_activity(thread).timestamp_ms(),
            })
            .collect();
        !self.rows.is_empty()
    }
}

impl ClientScreen {
    pub(super) fn refresh_threads(&mut self) {
        if let Some(list) = &mut self.threads
            && (!self
                .snapshot
                .channels
                .iter()
                .any(|item| item.id == list.parent)
                || !list.load(&self.session.cache()))
        {
            self.threads = None;
        }
    }
}

impl State {
    pub fn hover_thread_parent(&mut self, parent: ChannelId, inside: bool) {
        let Some(client) = self.client_mut() else {
            return;
        };
        if client.context.is_some() || client.threads.as_ref().is_some_and(|list| list.all) {
            return;
        }
        if let Some(list) = &mut client.threads
            && list.parent == parent
        {
            list.over_channel = inside;
            if !inside && !list.over_list {
                client.threads = None;
            }
        } else if inside {
            client.threads = Some(ThreadList {
                parent,
                channel: String::new(),
                rows: Vec::new(),
                all: false,
                over_channel: true,
                over_list: false,
            });
            client.refresh_threads();
        }
    }

    pub fn hover_thread_list(&mut self, parent: ChannelId, inside: bool) {
        if let Some(client) = self.client_mut()
            && let Some(list) = &mut client.threads
            && list.parent == parent
            && !list.all
        {
            list.over_list = inside;
            if !inside && !list.over_channel {
                client.threads = None;
            }
        }
    }

    pub fn show_all_threads(&mut self) {
        if let Some(client) = self.client_mut()
            && let Some(list) = &mut client.threads
        {
            list.all = true;
            client.refresh_threads();
        }
    }

    pub fn close_threads(&mut self) {
        if let Some(client) = self.client_mut() {
            client.threads = None;
        }
    }
}
