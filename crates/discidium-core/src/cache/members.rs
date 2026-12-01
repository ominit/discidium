use discidium_model::{ListGroup, ListItem, ListMember, ListOp, MemberListUpdate};

use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct MemberList {
    id: String,
    items: Vec<Option<ListItem>>,
}

impl Cache {
    pub fn member_list(&self, guild: GuildId) -> Vec<&ListItem> {
        self.member_lists
            .get(&guild)
            .map(|list| list.items.iter().flatten().collect())
            .unwrap_or_default()
    }

    pub(super) fn apply_member_list(&mut self, update: &MemberListUpdate) {
        let list = self.member_lists.entry(update.guild_id).or_default();
        if list.id != update.id {
            *list = MemberList {
                id: update.id.clone(),
                items: Vec::new(),
            };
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

    pub(super) fn list_from_members(&mut self, guild: GuildId, members: &[Member]) {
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
            },
        );
    }

    fn remember_member(&mut self, member: &ListMember, guild: GuildId) {
        self.users.insert(member.user.id, member.user.clone());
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
