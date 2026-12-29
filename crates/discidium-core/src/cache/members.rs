use discidium_model::{ListItem, ListMember, ListOp, MemberListUpdate};

use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct GuildMember {
    pub(super) nick: Option<String>,
    pub(super) roles: Vec<RoleId>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct MemberList {
    id: String,
    items: Vec<Option<ListItem>>,
    counts: Option<MemberCounts>,
}

impl MemberList {
    pub(super) const fn built(items: Vec<Option<ListItem>>, counts: Option<MemberCounts>) -> Self {
        Self {
            id: String::new(),
            items,
            counts,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemberCounts {
    pub online: u32,
    pub total: u32,
}

impl Cache {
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
        if list.id != update.id {
            *list = MemberList {
                id: update.id.clone(),
                items: Vec::new(),
                counts: None,
            };
        }
        if let (Some(online), Some(total)) = (update.online_count, update.member_count) {
            list.counts = Some(MemberCounts { online, total });
        }
        for op in &update.ops {
            match op {
                ListOp::Sync { range, items } => {
                    let [start, _] = *range;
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
                ListOp::Invalidate { range } => {
                    let [start, end] = *range;
                    for slot in list
                        .items
                        .iter_mut()
                        .skip(start)
                        .take(end.saturating_sub(start) + 1)
                    {
                        *slot = None;
                    }
                }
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
            let current = self
                .presences
                .entry(member.user.id)
                .or_insert_with(|| Presence {
                    user: PresenceUser { id: member.user.id },
                    status: presence.status,
                    client_status: ClientStatus::default(),
                    activities: Vec::new(),
                    guild_id: Some(guild),
                });
            current.status = presence.status;
            if matches!(presence.status, Status::Offline | Status::Invisible) {
                current.client_status = ClientStatus::default();
                current.activities.clear();
            } else {
                if let Some(devices) = &presence.client_status {
                    current.client_status.clone_from(devices);
                }
                if let Some(activities) = &presence.activities {
                    current.activities.clone_from(activities);
                }
            }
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
