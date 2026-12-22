use discidium_model::{ListGroup, ListItem, ListMember, ListOp, MemberListUpdate};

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

    pub fn member_counts(&self, guild: GuildId) -> Option<MemberCounts> {
        self.member_lists.get(&guild)?.counts
    }

    pub(super) fn apply_member_list(&mut self, update: &MemberListUpdate) {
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
        let mut seen = Vec::new();
        for op in &update.ops {
            match op {
                ListOp::Sync { range, items } => {
                    let [start, _] = *range;
                    for (offset, item) in items.iter().enumerate() {
                        set(&mut list.items, start + offset, item.clone());
                        seen.push(item.clone());
                    }
                }
                ListOp::Insert { index, item } => {
                    if *index <= list.items.len() {
                        list.items.insert(*index, Some(item.clone()));
                    } else {
                        set(&mut list.items, *index, item.clone());
                    }
                    seen.push(item.clone());
                }
                ListOp::Update { index, item } => {
                    set(&mut list.items, *index, item.clone());
                    seen.push(item.clone());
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
        for item in seen {
            if let ListItem::Member(member) = item {
                self.remember_member(&member, update.guild_id);
            }
        }
    }

    pub(super) fn has_lazy_member_list(&self, guild: GuildId) -> bool {
        self.member_lists
            .get(&guild)
            .is_some_and(|list| list.id != "members")
    }

    pub(super) fn remember_guild_member(&mut self, guild: GuildId, member: &Member) {
        if let Some(user) = &member.user {
            self.users.insert(user.id, user.clone());
        }
        if let Some(id) = member.id() {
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

    pub(super) fn list_from_members(&mut self, guild: GuildId, members: &[Member]) {
        for member in members {
            self.remember_guild_member(guild, member);
        }
        let items: Vec<Option<ListItem>> = std::iter::once(Some(ListItem::Group(ListGroup {
            id: "members".to_owned(),
            count: u32::try_from(members.len()).unwrap_or(u32::MAX),
        })))
        .chain(members.iter().filter_map(|member| {
            let user = member.user.clone()?;
            Some(Some(ListItem::Member(Box::new(ListMember {
                user,
                roles: member.roles.clone(),
                nick: member.nick.clone(),
                presence: None,
            }))))
        }))
        .collect();
        self.member_lists.insert(
            guild,
            MemberList {
                id: "members".to_owned(),
                items,
                counts: None,
            },
        );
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
        if let Some(presence) = &member.presence {
            let entry = self
                .presences
                .entry(member.user.id)
                .or_insert_with(|| Presence {
                    user: PresenceUser { id: member.user.id },
                    status: presence.status,
                    client_status: ClientStatus::default(),
                    activities: Vec::new(),
                    guild_id: Some(guild),
                });
            entry.status = presence.status;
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
