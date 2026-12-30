use discidium_model::{ListItem, ListMember, ListOp, MemberListUpdate};

use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct GuildMember {
    pub(super) nick: Option<String>,
    pub(super) roles: Vec<RoleId>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct MemberList {
    id: String,
    #[serde(default)]
    channel: Option<ChannelId>,
    #[serde(skip)]
    stale: bool,
    items: Vec<Option<ListItem>>,
    counts: Option<MemberCounts>,
}

impl MemberList {
    fn invalidate(&mut self, [start, end]: [usize; 2]) {
        let until = end.saturating_add(1).min(self.items.len());
        if let Some(rows) = self.items.get_mut(start..until) {
            rows.fill(None);
        }
    }

    pub(super) fn scoped_to(&self, channel: ChannelId) -> bool {
        self.id != "everyone" && self.channel == Some(channel)
    }

    pub(super) const fn built(items: Vec<Option<ListItem>>, counts: Option<MemberCounts>) -> Self {
        Self {
            id: String::new(),
            channel: None,
            stale: false,
            items,
            counts,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MemberCounts {
    pub online: u32,
    pub total: u32,
}

impl Cache {
    pub fn member_panel(
        &self,
        guild: GuildId,
        selected: Option<ChannelId>,
    ) -> (&[Option<ListItem>], Option<MemberCounts>) {
        if self.bot_access.is_none()
            && let Some(thread) = selected.and_then(|id| self.channel(id))
            && thread.kind.is_thread()
        {
            return self
                .thread_roster
                .as_ref()
                .filter(|roster| roster.guild == guild && roster.thread == thread.id)
                .map(|roster| (roster.list.items.as_slice(), roster.list.counts))
                .unwrap_or_default();
        }
        (self.member_rows(guild), self.member_counts(guild))
    }

    pub(super) fn restore_member_list(&mut self, guild: GuildId, mut list: MemberList) {
        if self.me().is_some_and(|me| me.bot) {
            if !self.bot_access.is_some_and(|access| access.members)
                || self.knows_everyone_in(guild)
            {
                return;
            }
        } else if list.id != "everyone"
            && !list.channel.is_some_and(|id| {
                self.channel(id).is_some_and(|channel| {
                    channel.guild_id == Some(guild)
                        && self.allowed_in(channel).contains(Permissions::VIEW_CHANNEL)
                })
            })
        {
            return;
        }
        for item in list.items.iter_mut().flatten() {
            if let ListItem::Member(member) = item {
                member.presence = None;
                let current = self
                    .users
                    .entry(member.user.id)
                    .or_insert_with(|| member.user.clone());
                member.user.clone_from(current);
            }
        }
        list.stale = true;
        self.member_lists.insert(guild, list);
    }

    pub(super) fn forget_list_member(&mut self, guild: GuildId, user: UserId) {
        if let Some(roster) = &mut self.thread_roster
            && roster.guild == guild
        {
            roster.users.remove(&user);
        }
        if let Some(list) = self.member_lists.get_mut(&guild) {
            for item in &mut list.items {
                if matches!(item, Some(ListItem::Member(member)) if member.user.id == user) {
                    *item = None;
                }
            }
        }
    }

    pub fn member_list(&self, guild: GuildId) -> Vec<&ListItem> {
        self.member_lists
            .get(&guild)
            .map(|list| list.items.iter().flatten().collect())
            .unwrap_or_default()
    }

    pub fn member_rows(&self, guild: GuildId) -> &[Option<ListItem>] {
        self.member_lists
            .get(&guild)
            .map(|list| list.items.as_slice())
            .unwrap_or_default()
    }

    pub fn member_counts(&self, guild: GuildId) -> Option<MemberCounts> {
        self.member_lists.get(&guild)?.counts
    }

    pub(super) fn apply_member_list(&mut self, update: &MemberListUpdate) {
        for op in &update.ops {
            let items = match op {
                ListOp::Sync { items, .. } => items.as_slice(),
                ListOp::Insert { item, .. } | ListOp::Update { item, .. } => {
                    std::slice::from_ref(item)
                }
                ListOp::Delete { .. } | ListOp::Invalidate { .. } => &[],
            };
            for item in items {
                if let ListItem::Member(member) = item {
                    self.remember_member(member, update.guild_id);
                }
            }
        }
        let list = self.member_lists.entry(update.guild_id).or_default();
        if list.id != update.id
            || list.stale
                && update
                    .ops
                    .iter()
                    .any(|op| matches!(op, ListOp::Sync { .. }))
        {
            *list = MemberList {
                id: update.id.clone(),
                channel: self.member_channels.get(&update.guild_id).copied(),
                ..MemberList::default()
            };
        }
        if let (Some(online), Some(total)) = (update.online_count, update.member_count) {
            list.counts = Some(MemberCounts { online, total });
        }
        for op in &update.ops {
            match op {
                ListOp::Sync { range, items } => {
                    let [start, end] = *range;
                    list.invalidate([start.saturating_add(items.len()), end]);
                    for (offset, item) in items.iter().enumerate() {
                        set(&mut list.items, start + offset, item.clone());
                    }
                }
                ListOp::Insert { index, item } => {
                    if *index <= list.items.len() {
                        list.items.insert(*index, Some(item.clone()));
                    } else {
                        set(&mut list.items, *index, item.clone());
                    }
                }
                ListOp::Update { index, item } => {
                    set(&mut list.items, *index, item.clone());
                }
                ListOp::Delete { index } => {
                    if *index < list.items.len() {
                        list.items.remove(*index);
                    }
                }
                ListOp::Invalidate { range } => list.invalidate(*range),
            }
        }
        if let Some(groups) = &update.groups {
            let mut rows = 0;
            for group in groups {
                if let Some(Some(ListItem::Group(shown))) = list.items.get_mut(rows)
                    && shown.id == group.id
                {
                    shown.count = group.count;
                }
                rows += group.count as usize + 1;
            }
            list.items.resize(rows, None);
        }
    }

    pub(super) fn remember_guild_member(&mut self, guild: GuildId, member: &Member) {
        if let Some(user) = &member.user {
            self.users.insert(user.id, user.clone());
        }
        if let Some(id) = member.id() {
            self.note_time_out(guild, id, member.communication_disabled_until.as_ref());
            self.guild_members.insert(
                (guild, id),
                GuildMember {
                    nick: member.nick.clone(),
                    roles: member.roles.clone(),
                },
            );
        }
    }

    pub fn nickname(&self, guild: GuildId, user: UserId) -> Option<&str> {
        self.guild_members
            .get(&(guild, user))
            .and_then(|member| member.nick.as_deref())
            .filter(|nick| !nick.is_empty())
    }

    pub fn role_color(&self, guild: GuildId, user: UserId) -> Option<u32> {
        let member = self.guild_members.get(&(guild, user))?;
        let info = self.guilds.get(&guild)?;
        info.roles
            .iter()
            .filter(|role| role.color != 0 && member.roles.contains(&role.id))
            .max_by_key(|role| (role.position, std::cmp::Reverse(role.id)))
            .map(|role| role.color)
    }

    pub fn mentions_me(&self, message: &Message) -> bool {
        let Some(me) = self.me.as_ref().map(|me| me.id) else {
            return false;
        };
        if message.mention_everyone || message.mentions.iter().any(|user| user.id == me) {
            return true;
        }
        let guild = message.guild_id.or_else(|| {
            self.channels
                .get(&message.channel_id)
                .and_then(|channel| channel.guild_id)
        });
        guild
            .and_then(|guild| self.guilds.get(&guild))
            .and_then(|info| info.my_roles.as_ref())
            .is_some_and(|roles| {
                message
                    .mention_roles
                    .iter()
                    .any(|role| roles.contains(role))
            })
    }

    fn remember_member(&mut self, member: &ListMember, guild: GuildId) {
        self.users.insert(member.user.id, member.user.clone());
        self.guild_members.insert(
            (guild, member.user.id),
            GuildMember {
                nick: member.nick.clone(),
                roles: member.roles.clone(),
            },
        );
        self.note_time_out(
            guild,
            member.user.id,
            member.communication_disabled_until.as_ref(),
        );
        if let Some(presence) = &member.presence {
            self.merge_presence(member.user.id, Some(guild), presence);
        }
    }
}

fn set(items: &mut Vec<Option<ListItem>>, index: usize, item: ListItem) {
    if items.len() <= index {
        items.resize(index + 1, None);
    }
    if let Some(slot) = items.get_mut(index) {
        *slot = Some(item);
    }
}

impl Cache {
    pub fn member_roles(&self, guild: GuildId, user: UserId) -> Vec<&Role> {
        let (Some(member), Some(info)) = (
            self.guild_members.get(&(guild, user)),
            self.guilds.get(&guild),
        ) else {
            return Vec::new();
        };
        let mut roles: Vec<&Role> = info
            .roles
            .iter()
            .filter(|role| role.id.get() != guild.get() && member.roles.contains(&role.id))
            .collect();
        roles.sort_by_key(|role| (std::cmp::Reverse(role.position), role.id));
        roles
    }
}

#[cfg(test)]
mod tests;
