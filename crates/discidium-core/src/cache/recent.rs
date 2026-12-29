use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct Refresh {
    last: Option<MessageId>,
    contiguous: Option<MessageId>,
}

impl Messages {
    pub fn needs_refresh(&self) -> bool {
        self.refresh_through.is_some()
    }

    fn newest_sent(&self) -> Option<MessageId> {
        self.entries
            .iter()
            .rev()
            .find(|row| row.state == MessageState::Sent)
            .map(|row| row.message.id)
    }

    pub(super) fn invalidate(&mut self) {
        let last = self.newest_sent();
        let contiguous = if self.history_loaded {
            last
        } else {
            self.refresh_through.and_then(|refresh| refresh.contiguous)
        };
        self.mark_stale(last, contiguous);
    }

    pub(super) fn discard_page(&mut self) {
        self.reached_start = false;
        self.mark_stale(self.newest_sent(), None);
    }

    fn mark_stale(&mut self, last: Option<MessageId>, contiguous: Option<MessageId>) {
        self.refresh_through = Some(Refresh { last, contiguous });
        self.history_loaded = false;
        self.detached = false;
    }

    pub(super) fn replace_stale(&mut self, page: &[Message], reached_start: bool) {
        let Some(refresh) = self.refresh_through.take() else {
            return;
        };
        let first = page.iter().map(|message| message.id).min();
        let overlaps = !reached_start && first.is_some_and(|id| self.get(id).is_some());
        let keep_older = overlaps && first <= refresh.contiguous;
        self.reached_start &= keep_older;
        self.entries.retain(|row| {
            let id = Some(row.message.id);
            row.state != MessageState::Sent
                || (id > refresh.last && (overlaps || id >= first))
                || (keep_older && id < first)
        });
    }
}

pub(super) struct Chat {
    guild: Option<GuildId>,
    id: ChannelId,
    history: Messages,
    preview: Option<Vec<MessageId>>,
}

fn is_dm(channel: &Channel) -> bool {
    channel.guild_id.is_none() && channel.kind.is_private()
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Direct {
    pub(super) history: Messages,
    preview: Option<Vec<MessageId>>,
}

pub(super) struct Restoring {
    token: Arc<()>,
    pending: BTreeSet<ChannelId>,
}

pub(crate) struct Load {
    token: Arc<()>,
    deleted: BTreeSet<MessageId>,
    updates: BTreeMap<MessageId, Vec<discidium_model::MessageUpdate>>,
}

impl Load {
    pub(crate) fn reconcile(mut self, messages: &mut Vec<Message>) -> BTreeSet<MessageId> {
        messages.retain_mut(|message| {
            if self.deleted.contains(&message.id) {
                return false;
            }
            if let Some(updates) = self.updates.remove(&message.id) {
                for update in updates {
                    update.apply(message);
                }
            }
            true
        });
        self.deleted
    }
}

impl Cache {
    pub(super) fn record_update(&mut self, update: &discidium_model::MessageUpdate) {
        if let Some(load) = self.loading_history.get_mut(&update.channel_id) {
            load.updates
                .entry(update.id)
                .or_default()
                .push(update.clone());
        }
    }

    pub(super) fn deleted(&mut self, channel: ChannelId, message: MessageId) {
        if let Some(load) = self.loading_history.get_mut(&channel) {
            load.deleted.insert(message);
        }
        if let Some(history) = self.messages.get_mut(&channel) {
            history.remove(message);
        }
        if let Some(dm) = self.waiting_dms.get_mut(&channel) {
            dm.history.remove(message);
        }
        for guild in self.waiting_chats.values_mut() {
            if let Some(history) = guild.get_mut(&channel) {
                history.remove(message);
                break;
            }
        }
        if let Some(pins) = self.pins.get_mut(&channel) {
            pins.retain(|pin| pin.id != message);
        }
        self.forget_reply(channel, message);
    }

    pub fn preview_waiting(&self, channel: ChannelId) -> bool {
        !self.loading_history.is_empty() && !self.history_loading(channel)
    }

    pub(crate) fn history_loading(&self, channel: ChannelId) -> bool {
        self.loading_history.contains_key(&channel)
    }

    pub(crate) fn start_history(&mut self, channel: ChannelId, preview: bool) -> Option<Arc<()>> {
        if self.history_loading(channel)
            || (preview && (!self.loading_history.is_empty() || self.history_stale(channel)))
        {
            return None;
        }
        let token = Arc::new(());
        self.loading_history.insert(
            channel,
            Load {
                token: Arc::clone(&token),
                deleted: BTreeSet::new(),
                updates: BTreeMap::new(),
            },
        );
        if preview {
            self.begin_preview(channel);
        }
        Some(token)
    }

    pub(crate) fn finish_history(&mut self, channel: ChannelId, token: &Arc<()>) -> Option<Load> {
        if !Arc::ptr_eq(&self.loading_history.get(&channel)?.token, token) {
            return None;
        }
        self.loading_history.remove(&channel)
    }

    pub fn history_stale(&self, channel: ChannelId) -> bool {
        self.messages
            .get(&channel)
            .is_some_and(Messages::needs_refresh)
    }

    pub(crate) fn can_ack_visible(&self, channel: ChannelId) -> bool {
        if self
            .channel(channel)
            .is_some_and(|info| info.kind.has_posts())
        {
            return true;
        }
        self.messages
            .get(&channel)
            .is_some_and(|history| history.history_loaded && !history.detached)
    }

    pub(crate) fn check_latest(&mut self, id: ChannelId, last: MessageId) {
        if let Some(history) = self.messages.get_mut(&id)
            && history.history_loaded
            && !history.detached
            && history.newest_sent().is_none_or(|newest| newest < last)
        {
            history.invalidate();
            self.loading_history.remove(&id);
        }
    }

    pub(crate) fn visit_chat(&mut self, channel: ChannelId) {
        self.take_preview(channel);
    }

    pub(super) fn take_chats(&mut self) -> Vec<Chat> {
        let mut chats = Vec::with_capacity(self.messages.len());
        let mut keep = |guild, id, mut history: Messages, preview| {
            let sent =
                |row: &MessageEntry| row.state == MessageState::Sent && !row.message.is_ephemeral();
            if !history.entries.iter().all(sent) {
                history.entries.retain(sent);
            }
            if history.entries.is_empty()
                && (history.detached || !history.history_loaded && !history.needs_refresh())
            {
                return;
            }
            history.invalidate();
            chats.push(Chat {
                guild,
                id,
                history,
                preview,
            });
        };
        for (guild, waiting) in std::mem::take(&mut self.waiting_chats) {
            for (id, history) in waiting {
                keep(Some(guild), id, self.with_arrivals(id, history), None);
            }
        }
        for (id, dm) in std::mem::take(&mut self.waiting_dms) {
            keep(None, id, self.with_arrivals(id, dm.history), dm.preview);
        }
        for (id, ids) in self.previews.drain(..) {
            if let Some(history) = self.messages.remove(&id)
                && let Some(channel) = self.channels.get(&id)
                && (channel.guild_id.is_some() || channel.kind.is_private())
            {
                keep(channel.guild_id, id, history, Some(ids));
            }
        }
        for (id, history) in std::mem::take(&mut self.messages) {
            if let Some(channel) = self.channel(id)
                && (channel.guild_id.is_some() || channel.kind.is_private())
            {
                keep(channel.guild_id, id, history, None);
            }
        }
        chats
    }

    fn with_arrivals(&mut self, id: ChannelId, mut history: Messages) -> Messages {
        if let Some(current) = self.messages.remove(&id) {
            for row in current.entries {
                history.upsert(row.message, row.state);
            }
        }
        history
    }

    pub(super) fn restore_chats(&mut self, chats: Vec<Chat>) {
        if self.required_action().is_some() {
            return;
        }
        for Chat {
            guild,
            id,
            history,
            preview,
        } in chats
        {
            if let Some(guild) = guild
                && self.guild(guild).is_some_and(|info| info.unavailable)
            {
                if preview.is_none() {
                    self.waiting_chats
                        .entry(guild)
                        .or_default()
                        .insert(id, history);
                }
            } else if guild.is_none()
                && self.channel(id).is_none()
                && (self.bot_access.is_some() || self.me().is_some_and(|me| me.bot))
            {
                self.waiting_dms.insert(id, Direct { history, preview });
            } else if self
                .channel(id)
                .is_some_and(|channel| channel.guild_id == guild)
                && self.can_restore_chat(id)
            {
                if let Some(ids) = preview {
                    self.restore_preview(id, ids);
                }
                self.messages.insert(id, history);
            }
        }
    }

    pub(super) fn restore_guild_chats(&mut self, guild: GuildId) {
        if self.guild(guild).is_none_or(|info| info.unavailable) {
            return;
        }
        let Some(chats) = self.waiting_chats.remove(&guild) else {
            return;
        };
        for (id, history) in chats {
            if self.channel(id).and_then(|channel| channel.guild_id) == Some(guild)
                && self.can_restore_chat(id)
            {
                let history = self.with_arrivals(id, history);
                self.messages.insert(id, history);
            }
        }
    }

    pub(super) fn restore_dm(&mut self, id: ChannelId) {
        let Some(dm) = self.waiting_dms.remove(&id) else {
            return;
        };
        if self.channel(id).is_some_and(is_dm) && self.can_restore_chat(id) {
            if let Some(ids) = dm.preview {
                self.restore_preview(id, ids);
            }
            let history = self.with_arrivals(id, dm.history);
            self.messages.insert(id, history);
        }
    }

    pub(super) fn forget_dm(&mut self, id: ChannelId) {
        if self.waiting_dms.remove(&id).is_some() {
            self.version = self.version.wrapping_add(1);
        }
        if let Some(batch) = &mut self.restoring_dms {
            batch.pending.remove(&id);
        }
    }

    pub(crate) fn begin_conversations(&mut self, channels: &[ChannelId]) -> Arc<()> {
        let token = Arc::new(());
        let pending = channels
            .iter()
            .copied()
            .filter(|&id| self.channel(id).is_none())
            .collect::<BTreeSet<_>>();
        let before = self.waiting_dms.len();
        self.waiting_dms.retain(|id, _| pending.contains(id));
        if before != self.waiting_dms.len() {
            self.version = self.version.wrapping_add(1);
        }
        self.restoring_dms = Some(Restoring {
            token: Arc::clone(&token),
            pending,
        });
        token
    }

    pub(crate) fn restoring_dm(&self, token: &Arc<()>, id: ChannelId) -> bool {
        self.restoring_dms
            .as_ref()
            .is_some_and(|batch| Arc::ptr_eq(&batch.token, token) && batch.pending.contains(&id))
    }

    pub(crate) fn finish_dm(
        &mut self,
        token: &Arc<()>,
        id: ChannelId,
        channel: Option<Channel>,
    ) -> bool {
        if !self.restoring_dm(token, id) {
            return false;
        }
        if self.channel(id).is_none()
            && let Some(channel) = channel
            && channel.id == id
            && is_dm(&channel)
        {
            self.apply(&Event::ChannelCreate(Box::new(channel)));
        }
        self.forget_dm(id);
        self.channel(id).is_some_and(is_dm)
    }

    pub(crate) fn finish_conversations(&mut self, token: &Arc<()>) -> bool {
        self.restoring_dms
            .take_if(|batch| Arc::ptr_eq(&batch.token, token))
            .is_some()
    }

    pub(crate) fn forget_stale(&mut self, channel: ChannelId) {
        self.discard_stale_reply(channel);
        if let Some(history) = self.messages.get_mut(&channel)
            && history.needs_refresh()
        {
            history.replace_stale(&[], false);
            self.version = self.version.wrapping_add(1);
        }
    }
}

#[cfg(test)]
mod tests;
