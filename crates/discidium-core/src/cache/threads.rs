use discidium_model::gateway::{ThreadListSync, ThreadMembersUpdate};
use discidium_model::{ForumTag, ThreadMember};

use super::reconnect::Fetch;
use super::*;

const HIDDEN_AFTER_MINUTES: u64 = 4_320;

impl Cache {
    pub fn is_joined(&self, thread: ChannelId) -> bool {
        self.joined_threads.contains(&thread)
    }

    pub fn is_listed(&self, thread: &Channel, now_ms: u64) -> bool {
        let quiet_after = thread
            .thread_metadata
            .as_ref()
            .and_then(|metadata| metadata.auto_archive_duration)
            .unwrap_or(HIDDEN_AFTER_MINUTES)
            .saturating_mul(60_000);
        let active = self.thread_activity(thread).timestamp_ms();
        self.is_joined(thread.id)
            && (self.mentions(thread.id) > 0 || now_ms.saturating_sub(active) < quiet_after)
    }

    pub fn thread_on(&self, message: &Message) -> Option<&Channel> {
        self.channels
            .get(&message.id.cast())
            .filter(|thread| thread.parent_id == Some(message.channel_id))
    }

    pub fn latest_reply(&self, thread: ChannelId) -> Option<&Message> {
        self.latest_replies.get(&thread)
    }

    pub(crate) fn ask_latest_reply(&mut self, thread: ChannelId, asked: Instant) -> bool {
        if self.asked_replies.contains_key(&thread) || !self.can_restore_chat(thread) {
            return false;
        }
        self.asked_replies.insert(thread, Fetch::Loading(asked));
        true
    }

    pub(crate) fn finish_latest_reply(
        &mut self,
        thread: ChannelId,
        asked: Instant,
        page: Option<&[Message]>,
    ) {
        if self.asked_replies.get(&thread) != Some(&Fetch::Loading(asked)) {
            return;
        }
        self.asked_replies.remove(&thread);
        if let Some(page) = page {
            self.clear_reply(thread);
            if self.can_restore_chat(thread)
                && let Some(reply) = page.first().filter(|reply| reply.channel_id == thread)
            {
                self.note_reply(reply);
            }
            self.asked_replies.insert(thread, Fetch::Current);
        }
    }

    pub(super) fn clear_reply(&mut self, thread: ChannelId) {
        self.asked_replies.remove(&thread);
        if self.latest_replies.remove(&thread).is_some() {
            self.version = self.version.wrapping_add(1);
        }
    }

    pub(super) fn discard_stale_reply(&mut self, thread: ChannelId) {
        if self.asked_replies.get(&thread) != Some(&Fetch::Current) {
            self.clear_reply(thread);
        }
    }

    pub(crate) fn note_reply(&mut self, message: &Message) {
        let in_thread = self
            .channels
            .get(&message.channel_id)
            .is_some_and(|channel| channel.kind.is_thread());
        let newer = self
            .latest_replies
            .get(&message.channel_id)
            .is_none_or(|latest| {
                latest.id < message.id
                    || latest.id == message.id
                        && self.asked_replies.get(&message.channel_id) != Some(&Fetch::Current)
            });
        if in_thread && newer && message.kind != THREAD_STARTER {
            self.version = self.version.wrapping_add(1);
            self.asked_replies
                .insert(message.channel_id, Fetch::Current);
            self.latest_replies
                .insert(message.channel_id, message.clone());
        }
    }

    pub(super) fn forget_reply(&mut self, thread: ChannelId, message: MessageId) {
        self.forget_waiting_reply(thread, message);
        if let Some(count) = self
            .channels
            .get_mut(&thread)
            .and_then(|channel| channel.message_count.as_mut())
        {
            *count = count.saturating_sub(1);
        }
        if self
            .latest_replies
            .get(&thread)
            .is_none_or(|latest| latest.id != message)
        {
            return;
        }
        self.clear_reply(thread);
        let before = self
            .messages
            .get(&thread)
            .and_then(|messages| {
                messages
                    .entries
                    .iter()
                    .rev()
                    .find(|row| row.state == MessageState::Sent)
            })
            .map(|entry| entry.message.clone());
        if let Some(before) = before {
            self.note_reply(&before);
        }
    }

    pub(super) fn thread_parent<'a>(&'a self, channel: &'a Channel) -> &'a Channel {
        channel
            .parent_id
            .filter(|_| channel.kind.is_thread())
            .and_then(|parent| self.channels.get(&parent))
            .unwrap_or(channel)
    }

    pub(super) fn take_threads(&mut self, channel: ChannelId, messages: &mut [Message]) {
        let guild = self.channels.get(&channel).and_then(|c| c.guild_id);
        for message in messages {
            if let Some(mut thread) = message.thread.take() {
                thread.guild_id = guild;
                self.insert_thread(*thread);
            }
        }
    }

    pub(super) fn note_thread_member(&mut self, member: &ThreadMember, channel: Option<ChannelId>) {
        if let Some(id) = channel.or(member.id)
            && member.id.is_none_or(|thread| thread == id)
            && member
                .user_id
                .is_none_or(|user| self.me.as_ref().is_some_and(|me| me.id == user))
        {
            self.joined_threads.insert(id);
        }
    }

    pub(super) fn insert_thread(&mut self, thread: Channel) {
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
        if thread.message_count == Some(0) {
            self.clear_reply(thread.id);
        }
        self.insert_channel(thread);
    }

    pub(super) fn sync_threads(&mut self, sync: &ThreadListSync) {
        let Some(info) = self.guilds.get(&sync.guild_id) else {
            return;
        };
        let synced: BTreeSet<ChannelId> = sync.threads.iter().map(|thread| thread.id).collect();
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
            if sync.members.is_some() {
                self.forget_thread_membership(thread.id);
            }
            let mut thread = thread.clone();
            thread.guild_id = Some(sync.guild_id);
            self.insert_thread(thread);
        }
        for latest in &sync.most_recent_messages {
            self.note_reply(latest);
        }
        if let Some(members) = &sync.members {
            for member in members {
                if member.id.is_some_and(|id| synced.contains(&id)) {
                    self.note_thread_member(member, None);
                }
            }
        }
    }

    fn forget_thread_membership(&mut self, id: ChannelId) {
        self.joined_threads.remove(&id);
        if let Some(thread) = self.channels.get_mut(&id) {
            thread.member = None;
        }
    }

    pub(super) fn update_thread_members(&mut self, update: &ThreadMembersUpdate) {
        self.update_thread_roster(update);
        let Some(me) = self.me.as_ref().map(|me| me.id) else {
            return;
        };
        if update
            .added_members
            .iter()
            .any(|member| member.user_id == me)
        {
            self.joined_threads.insert(update.id);
        }
        if update.removed_member_ids.contains(&me) {
            self.forget_thread_membership(update.id);
            if !self.can_restore_chat(update.id) {
                self.clear_reply(update.id);
            }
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
            self.note_thread_member(member, None);
        }
    }

    pub fn usable_tags<'a>(&self, forum: &'a Channel) -> Vec<&'a ForumTag> {
        let manages = self
            .permissions(forum)
            .contains(Permissions::MANAGE_THREADS);
        forum
            .available_tags
            .iter()
            .filter(|tag| manages || !tag.moderated)
            .collect()
    }

    pub fn thread_activity(&self, thread: &Channel) -> MessageId {
        thread
            .last_message_id
            .max(self.latest_reply(thread.id).map(|message| message.id))
            .unwrap_or(thread.id.cast())
    }

    pub fn active_threads(&self, parent: &Channel) -> Vec<&Channel> {
        let Some(info) = parent.guild_id.and_then(|guild| self.guilds.get(&guild)) else {
            return Vec::new();
        };
        let mut threads: Vec<&Channel> = info
            .channels
            .iter()
            .filter_map(|id| self.channels.get(id))
            .filter(|thread| {
                thread.kind.is_thread()
                    && thread.parent_id == Some(parent.id)
                    && !thread.is_archived()
            })
            .collect();
        threads.sort_by_key(|thread| std::cmp::Reverse(self.thread_activity(thread)));
        threads
    }
}
