use discidium_model::{Ban, Invite, TimeOut};

use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Listing<T> {
    Loading,
    Failed(String),
    Ready(T),
}

impl<T> Listing<T> {
    const fn ready_mut(&mut self) -> Option<&mut T> {
        match self {
            Self::Ready(found) => Some(found),
            Self::Loading | Self::Failed(_) => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bans {
    pub people: BTreeMap<UserId, Ban>,
    pub more: bool,
}

#[derive(Default)]
pub(super) struct Servers {
    invites: BTreeMap<GuildId, Listing<Vec<Invite>>>,
    bans: BTreeMap<GuildId, Listing<Bans>>,
    pub(super) timed_out: BTreeMap<(GuildId, UserId), u64>,
}

fn now_ms() -> u64 {
    crate::session::now_ms()
}

impl Cache {
    pub fn invites(&self, guild: GuildId) -> Option<&Listing<Vec<Invite>>> {
        self.servers.invites.get(&guild)
    }

    pub fn bans(&self, guild: GuildId) -> Option<&Listing<Bans>> {
        self.servers.bans.get(&guild)
    }

    pub(crate) fn set_invites(&mut self, guild: GuildId, mut invites: Listing<Vec<Invite>>) {
        self.version = self.version.wrapping_add(1);
        if let Listing::Ready(invites) = &mut invites {
            invites.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        }
        self.servers.invites.insert(guild, invites);
    }

    pub(crate) fn add_invite(&mut self, invite: &Invite) {
        self.version = self.version.wrapping_add(1);
        if let Some(known) = invite
            .guild_id
            .and_then(|guild| self.servers.invites.get_mut(&guild))
            .and_then(Listing::ready_mut)
        {
            known.retain(|other| other.code != invite.code);
            known.insert(0, invite.clone());
        }
    }

    pub(crate) fn remove_invite(&mut self, guild: GuildId, code: &str) {
        self.version = self.version.wrapping_add(1);
        if let Some(known) = self
            .servers
            .invites
            .get_mut(&guild)
            .and_then(Listing::ready_mut)
        {
            known.retain(|invite| invite.code != code);
        }
    }

    pub(crate) fn set_bans(&mut self, guild: GuildId, bans: Listing<Bans>) {
        self.version = self.version.wrapping_add(1);
        self.servers.bans.insert(guild, bans);
    }

    pub(crate) fn add_bans(&mut self, guild: GuildId, page: Vec<Ban>, more: bool) {
        self.version = self.version.wrapping_add(1);
        for ban in &page {
            self.users.insert(ban.user.id, ban.user.clone());
        }
        let listing = self.servers.bans.entry(guild).or_insert(Listing::Loading);
        let mut bans = listing.ready_mut().map(std::mem::take).unwrap_or_default();
        bans.more = more;
        bans.people
            .extend(page.into_iter().map(|ban| (ban.user.id, ban)));
        *listing = Listing::Ready(bans);
    }

    pub(super) fn ban_changed(&mut self, guild: GuildId, user: &User, banned: bool) {
        let Some(known) = self
            .servers
            .bans
            .get_mut(&guild)
            .and_then(Listing::ready_mut)
        else {
            return;
        };
        if !banned {
            known.people.remove(&user.id);
            return;
        }
        known.people.entry(user.id).or_insert_with(|| Ban {
            user: user.clone(),
            reason: None,
        });
    }

    pub(crate) fn explain_ban(&mut self, guild: GuildId, user: UserId, given: Option<String>) {
        self.version = self.version.wrapping_add(1);
        let person = self.users.get(&user).cloned();
        let Some(known) = self
            .servers
            .bans
            .get_mut(&guild)
            .and_then(Listing::ready_mut)
        else {
            return;
        };
        if let Some(ban) = known.people.get_mut(&user) {
            ban.reason = given;
        } else if let Some(user) = person {
            known.people.insert(
                user.id,
                Ban {
                    user,
                    reason: given,
                },
            );
        }
    }

    pub fn timed_out_until(&self, guild: GuildId, user: UserId) -> Option<u64> {
        let until = *self.servers.timed_out.get(&(guild, user))?;
        (until > now_ms()).then_some(until)
    }

    pub(super) fn note_time_out(&mut self, guild: GuildId, user: UserId, heard: Option<&TimeOut>) {
        let Some(TimeOut(until)) = heard else {
            return;
        };
        let until = until
            .as_deref()
            .and_then(|until| until.parse::<jiff::Timestamp>().ok())
            .and_then(|until| u64::try_from(until.as_millisecond()).ok());
        match until {
            Some(until) => {
                self.servers.timed_out.insert((guild, user), until);
            }
            None => {
                self.servers.timed_out.remove(&(guild, user));
            }
        }
    }

    pub(crate) fn member_changed(&mut self, guild: GuildId, member: &Member) {
        self.version = self.version.wrapping_add(1);
        self.remember_guild_member(guild, member);
        self.build_member_list(guild);
    }

    pub(crate) fn role_changed(&mut self, guild: GuildId, user: UserId, role: RoleId, given: bool) {
        self.version = self.version.wrapping_add(1);
        let change = |roles: &mut Vec<RoleId>| {
            roles.retain(|held| *held != role);
            if given {
                roles.push(role);
            }
        };
        if let Some(member) = self.guild_members.get_mut(&(guild, user)) {
            change(&mut member.roles);
        }
        if self.me.as_ref().is_some_and(|me| me.id == user)
            && let Some(mine) = self
                .guilds
                .get_mut(&guild)
                .and_then(|info| info.my_roles.as_mut())
        {
            change(mine);
        }
        self.build_member_list(guild);
    }

    pub(crate) fn member_left(&mut self, guild: GuildId, user: UserId) {
        self.version = self.version.wrapping_add(1);
        self.guild_members.remove(&(guild, user));
        self.build_member_list(guild);
    }

    pub fn voice_state(
        &self,
        guild: GuildId,
        user: UserId,
    ) -> Option<&discidium_model::VoiceState> {
        self.voice.get(&(guild, user))
    }
}

#[cfg(test)]
mod tests;
