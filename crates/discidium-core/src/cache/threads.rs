use discidium_model::ThreadMember;
use discidium_model::gateway::{ThreadListSync, ThreadMembersUpdate};

use super::*;

impl Cache {
    pub fn is_joined(&self, thread: ChannelId) -> bool {
        self.joined_threads.contains(&thread)
    }

    pub fn threads_in(&self, parent: &Channel) -> Vec<&Channel> {
        let Some(info) = parent.guild_id.and_then(|guild| self.guilds.get(&guild)) else {
            return Vec::new();
        };
        let bot = self.me.as_ref().is_some_and(|me| me.bot);
        let mut threads: Vec<&Channel> = info
            .channels
            .iter()
            .filter_map(|id| self.channels.get(id))
            .filter(|thread| {
                thread.kind.is_thread()
                    && thread.parent_id == Some(parent.id)
                    && !thread.is_archived()
                    && (bot || self.joined_threads.contains(&thread.id))
            })
            .collect();
        threads.sort_by_key(|thread| thread.id);
        threads
    }

    pub(super) fn insert_thread(&mut self, thread: Channel) {
        let me = self.me.as_ref().map(|me| me.id);
        if me.is_some()
            && (thread.owner_id == me
                || thread
                    .member
                    .as_ref()
                    .is_some_and(|member| member.user_id.is_none() || member.user_id == me))
        {
            self.joined_threads.insert(thread.id);
        }
        let previous = self.channels.get(&thread.id).cloned();
        let mut thread = thread;
        if let Some(previous) = previous {
            if thread.guild_id.is_none() {
                thread.guild_id = previous.guild_id;
            }
            if thread.member.is_none() {
                thread.member = previous.member;
            }
        }
        self.insert_channel(thread);
    }

    pub(super) fn sync_threads(&mut self, sync: &ThreadListSync) {
        let Some(info) = self.guilds.get(&sync.guild_id) else {
            return;
        };
        let synced: Vec<ChannelId> = sync.threads.iter().map(|thread| thread.id).collect();
        let stale: Vec<ChannelId> = info
            .channels
            .iter()
            .filter_map(|id| self.channels.get(id))
            .filter(|channel| {
                channel.kind.is_thread()
                    && !synced.contains(&channel.id)
                    && sync.channel_ids.as_ref().is_none_or(|parents| {
                        channel
                            .parent_id
                            .is_some_and(|parent| parents.contains(&parent))
                    })
            })
            .map(|channel| channel.id)
            .collect();
        for id in stale {
            if let Some(thread) = self.channels.get_mut(&id) {
                thread.thread_metadata.get_or_insert_default().archived = true;
            }
        }

        for thread in &sync.threads {
            let mut thread = thread.clone();
            thread.guild_id = Some(sync.guild_id);
            self.insert_thread(thread);
        }
        for member in &sync.members {
            if let Some(thread) = member.id {
                self.joined_threads.insert(thread);
            }
        }
    }

    pub(super) fn update_thread_members(&mut self, update: &ThreadMembersUpdate) {
        let Some(me) = self.me.as_ref().map(|me| me.id) else {
            return;
        };
        if update
            .added_members
            .iter()
            .any(|member| member.user_id == Some(me))
        {
            self.joined_threads.insert(update.id);
        }
        if update.removed_member_ids.contains(&me) {
            self.joined_threads.remove(&update.id);
        }
    }
}

impl Cache {
    pub fn add_threads(&mut self, guild: GuildId, threads: &[Channel], members: &[ThreadMember]) {
        self.version = self.version.wrapping_add(1);
        for thread in threads {
            let mut thread = thread.clone();
            thread.guild_id = Some(guild);
            self.insert_thread(thread);
        }
        for member in members {
            if let Some(thread) = member.id {
                self.joined_threads.insert(thread);
            }
        }
    }

    pub fn mark_forum_loaded(&mut self, forum: ChannelId) {
        self.version = self.version.wrapping_add(1);
        self.loaded_forums.insert(forum);
    }

    pub fn forum_loaded(&self, forum: ChannelId) -> bool {
        self.loaded_forums.contains(&forum)
    }

    pub fn forum_posts(&self, forum: &Channel) -> Vec<&Channel> {
        let Some(info) = forum.guild_id.and_then(|guild| self.guilds.get(&guild)) else {
            return Vec::new();
        };
        let mut posts: Vec<&Channel> = info
            .channels
            .iter()
            .filter_map(|id| self.channels.get(id))
            .filter(|thread| {
                thread.kind.is_thread()
                    && thread.parent_id == Some(forum.id)
                    && !thread.is_archived()
            })
            .collect();
        posts.sort_by_key(|thread| {
            std::cmp::Reverse(
                thread
                    .last_message_id
                    .map_or(thread.id.get(), |id| id.get()),
            )
        });
        posts
    }
}
