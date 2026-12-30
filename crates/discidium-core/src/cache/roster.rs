use discidium_model::gateway::{GuildMembersChunk, PresenceUpdate};
use discidium_model::{ListGroup, ListItem, ListMember, PartialPresence};

use super::*;

const LONGEST_LIST: usize = 1_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BotAccess {
    pub members: bool,
    pub presences: bool,
}

impl Cache {
    pub const fn bot_access(&self) -> Option<BotAccess> {
        self.bot_access
    }

    pub(crate) const fn set_bot_access(&mut self, access: BotAccess) {
        self.bot_access = Some(access);
    }

    pub(crate) fn ask_members(&mut self, guild: GuildId) -> bool {
        if !self.bot_access.is_some_and(|access| access.members) {
            return false;
        }
        !self.knows_everyone_in(guild) && self.asked_members.insert(guild)
    }

    pub(crate) fn knows_everyone_in(&self, guild: GuildId) -> bool {
        let total = self.guild(guild).and_then(|info| info.member_count);
        let known = self.members_of(guild).count();
        total.is_some_and(|total| u32::try_from(known).unwrap_or(u32::MAX) >= total)
    }

    fn members_of(&self, guild: GuildId) -> impl Iterator<Item = (UserId, &GuildMember)> {
        self.guild_members
            .range((guild, UserId::new(0))..=(guild, UserId::new(u64::MAX)))
            .map(|((_, user), member)| (*user, member))
    }

    fn is_online(&self, user: UserId) -> bool {
        self.presences.get(&user).is_some_and(|presence| {
            presence.status.active()
                || (presence.status == Status::Unknown && presence.client_status.any_active())
        })
    }

    pub fn set_own_presence(&mut self, sent: &PresenceUpdate) {
        let Some(me) = self.me.as_ref().map(|me| me.id) else {
            return;
        };
        let client_status = self
            .presences
            .get(&me)
            .map(|presence| presence.client_status.clone())
            .unwrap_or_default();
        self.version = self.version.wrapping_add(1);
        self.set_presence(&Presence {
            user: PresenceUser { id: me },
            status: sent.status,
            client_status,
            activities: sent.activities.clone(),
            guild_id: None,
        });
    }

    pub(super) fn set_presence(&mut self, presence: &Presence) {
        let user = presence.user.id;
        let before = self.is_online(user);
        self.presences.insert(user, presence.clone());
        self.refresh_rosters(user, before);
    }

    pub(super) fn apply_presence_update(&mut self, presence: &PartialPresence) {
        let Some(user) = presence.id() else {
            return;
        };
        let before = self.is_online(user);
        self.merge_presence(user, None, presence);
        self.refresh_rosters(user, before);
    }

    fn refresh_rosters(&mut self, user: UserId, before: bool) {
        if before == self.is_online(user) {
            return;
        }
        if let Some(roster) = &self.thread_roster
            && roster.users.contains(&user)
        {
            self.build_member_list(roster.guild);
        }
        if self.bot_access.is_some() {
            let shared: Vec<GuildId> = self
                .guild_order
                .iter()
                .copied()
                .filter(|guild| self.guild_members.contains_key(&(*guild, user)))
                .collect();
            for guild in shared {
                self.build_member_list(guild);
            }
        }
    }

    pub(super) fn add_members(&mut self, chunk: &GuildMembersChunk) {
        for member in &chunk.members {
            self.remember_guild_member(chunk.guild_id, member);
        }
        self.remember_presences(&chunk.presences, Some(chunk.guild_id));
        if chunk.chunk_index + 1 >= chunk.chunk_count {
            self.build_member_list(chunk.guild_id);
        }
    }

    pub(super) fn build_member_list(&mut self, guild: GuildId) {
        let Some(info) = self.guilds.get(&guild) else {
            return;
        };
        if let Some(access) = self.bot_access {
            let list = self.group_members(info, self.members_of(guild), access.presences);
            self.member_lists.insert(guild, list);
        } else if let Some(roster) = self.thread_roster.as_ref().filter(|r| r.guild == guild) {
            let unknown = GuildMember::default();
            let people = roster
                .users
                .iter()
                .map(|&id| (id, self.guild_members.get(&(guild, id)).unwrap_or(&unknown)));
            let list = self.group_members(info, people, true);
            if let Some(roster) = &mut self.thread_roster {
                roster.list = list;
            }
        }
    }

    fn group_members<'a>(
        &self,
        info: &GuildInfo,
        people: impl Iterator<Item = (UserId, &'a GuildMember)>,
        presences: bool,
    ) -> members::MemberList {
        let mut hoisted: Vec<&Role> = info.roles.iter().filter(|role| role.hoist).collect();
        hoisted.sort_by_key(|role| (std::cmp::Reverse(role.position), role.id));
        let rest = hoisted.len();
        let mut groups: Vec<(String, Vec<(String, ListMember)>)> = hoisted
            .iter()
            .map(|role| role.id.to_string())
            .chain(if presences {
                vec!["online".to_owned(), "offline".to_owned()]
            } else {
                vec!["members".to_owned()]
            })
            .map(|id| (id, Vec::new()))
            .collect();
        let mut online = 0_u32;
        let mut total = 0_u32;
        for (id, member) in people {
            let Some(user) = self.users.get(&id) else {
                continue;
            };
            let here = !presences || self.is_online(id);
            total += 1;
            online += u32::from(here);
            let slot = if here {
                hoisted
                    .iter()
                    .position(|role| member.roles.contains(&role.id))
                    .unwrap_or(rest)
            } else {
                rest + 1
            };
            if let Some((_, members)) = groups.get_mut(slot) {
                let name = member
                    .nick
                    .as_deref()
                    .unwrap_or_else(|| user.display_name());
                members.push((
                    name.to_lowercase(),
                    ListMember {
                        user: user.clone(),
                        roles: member.roles.clone(),
                        nick: member.nick.clone(),
                        communication_disabled_until: None,
                        presence: None,
                    },
                ));
            }
        }
        let mut items = Vec::new();
        for (id, mut members) in groups {
            if members.is_empty() {
                continue;
            }
            members.sort_by(|(a, _), (b, _)| a.cmp(b));
            items.push(Some(ListItem::Group(ListGroup {
                id,
                count: u32::try_from(members.len()).unwrap_or(u32::MAX),
            })));
            items.extend(
                members
                    .into_iter()
                    .map(|(_, member)| Some(ListItem::Member(Box::new(member)))),
            );
        }
        if self.bot_access.is_some() {
            items.truncate(LONGEST_LIST);
        }
        let counts = presences.then_some(MemberCounts { online, total });
        members::MemberList::built(items, counts)
    }
}

impl Cache {
    pub(super) fn open_bot_dm(&mut self, message: &Message) {
        let is_new = message.guild_id.is_none() && !self.channels.contains_key(&message.channel_id);
        let from_someone = self
            .me
            .as_ref()
            .is_some_and(|me| me.id != message.author.id);
        if self.bot_access.is_some() && is_new && from_someone {
            self.insert_channel(Channel::direct(message.channel_id, message.author.clone()));
        }
    }
}
