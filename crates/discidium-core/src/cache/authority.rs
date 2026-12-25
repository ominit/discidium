use std::cmp::Reverse;

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    owner: bool,
    position: i32,
    role: Reverse<RoleId>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemberPowers {
    pub kick: bool,
    pub ban: bool,
    pub time_out: bool,
    pub nickname: bool,
    pub roles: bool,
    pub mute: bool,
    pub deafen: bool,
    pub relocate: bool,
}

impl MemberPowers {
    pub fn any(self) -> bool {
        self != Self::default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChannelPowers {
    pub edit: bool,
    pub permissions: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ServerPowers {
    pub owns: bool,
    pub invite: bool,
    pub edit: bool,
    pub invites: bool,
    pub bans: bool,
    pub roles: bool,
    pub channels: bool,
    pub delete: bool,
}

impl ServerPowers {
    pub const fn settings(self) -> bool {
        self.edit || self.invites || self.bans || self.roles || self.delete
    }
}

const fn timed_out_keeps() -> Permissions {
    Permissions(Permissions::VIEW_CHANNEL.0 | Permissions::READ_MESSAGE_HISTORY.0)
}

impl Cache {
    fn my_id(&self) -> Option<UserId> {
        self.me.as_ref().map(|me| me.id)
    }

    fn roles_of(&self, guild: GuildId, user: UserId) -> Option<&[RoleId]> {
        let info = self.guilds.get(&guild)?;
        if self.my_id() == Some(user)
            && let Some(mine) = &info.my_roles
        {
            return Some(mine);
        }
        self.guild_members
            .get(&(guild, user))
            .map(|member| member.roles.as_slice())
    }

    fn viewer(&self, guild: GuildId, user: UserId) -> Option<Viewer<'_>> {
        let info = self.guilds.get(&guild)?;
        let owns = info.owner_id == Some(user);
        Some(Viewer {
            guild,
            owner: info.owner_id,
            roles: &info.roles,
            user,
            user_roles: self
                .roles_of(guild, user)
                .or_else(|| owns.then_some(&[][..]))?,
        })
    }

    pub(super) fn after_time_out(&self, guild: GuildId, allowed: Permissions) -> Permissions {
        let silenced = allowed != Permissions::ALL
            && self
                .my_id()
                .is_some_and(|me| self.timed_out_until(guild, me).is_some());
        if silenced {
            Permissions(allowed.0 & timed_out_keeps().0)
        } else {
            allowed
        }
    }

    pub fn guild_permissions(&self, guild: GuildId) -> Permissions {
        self.my_id()
            .and_then(|me| self.viewer(guild, me))
            .map_or(Permissions::NONE, |viewer| {
                self.after_time_out(guild, viewer.base())
            })
    }

    pub fn allowed_in(&self, channel: &Channel) -> Permissions {
        let Some(guild) = channel.guild_id else {
            return Permissions::NONE;
        };
        let overwrites = &self.thread_parent(channel).permission_overwrites;
        self.my_id()
            .and_then(|me| self.viewer(guild, me))
            .map_or(Permissions::NONE, |viewer| {
                self.after_time_out(guild, viewer.in_channel(overwrites))
            })
    }

    fn rank(&self, guild: GuildId, user: UserId) -> Option<Rank> {
        let info = self.guilds.get(&guild)?;
        let everyone = Rank {
            owner: info.owner_id == Some(user),
            position: 0,
            role: Reverse(guild.cast()),
        };
        if everyone.owner {
            return Some(everyone);
        }
        let held = self.roles_of(guild, user)?;
        info.roles
            .iter()
            .filter(|role| held.contains(&role.id))
            .map(|role| Rank {
                position: role.position,
                role: Reverse(role.id),
                ..everyone
            })
            .chain([everyone])
            .max()
    }

    pub fn outranks(&self, guild: GuildId, user: UserId) -> bool {
        let Some(me) = self.my_id().filter(|me| *me != user) else {
            return false;
        };
        matches!(
            (self.rank(guild, me), self.rank(guild, user)),
            (Some(mine), Some(theirs)) if mine > theirs
        )
    }

    pub fn is_member(&self, guild: GuildId, user: UserId) -> bool {
        self.guild_members.contains_key(&(guild, user))
    }

    pub fn can_manage_role(&self, guild: GuildId, role: &Role) -> bool {
        let beneath = self
            .my_id()
            .and_then(|me| self.rank(guild, me))
            .is_some_and(|mine| {
                mine > Rank {
                    owner: false,
                    position: role.position,
                    role: Reverse(role.id),
                }
            });
        beneath
            && self
                .guild_permissions(guild)
                .contains(Permissions::MANAGE_ROLES)
    }

    pub fn assignable_roles(&self, guild: GuildId) -> Vec<&Role> {
        let Some(info) = self.guilds.get(&guild) else {
            return Vec::new();
        };
        let mut roles: Vec<&Role> = info
            .roles
            .iter()
            .filter(|role| {
                role.id != guild.cast() && !role.managed && self.can_manage_role(guild, role)
            })
            .collect();
        roles.sort_by_key(|role| (Reverse(role.position), role.id));
        roles
    }

    pub fn member_powers(&self, guild: GuildId, user: UserId) -> MemberPowers {
        let allowed = self.guild_permissions(guild);
        let own = self.my_id() == Some(user);
        let member = own || self.is_member(guild, user);
        let above = member && self.outranks(guild, user);
        let owner = self
            .guilds
            .get(&guild)
            .is_some_and(|info| info.owner_id == Some(user));
        let shielded = self
            .viewer(guild, user)
            .is_some_and(|viewer| viewer.base() == Permissions::ALL);
        let in_voice = self
            .voice_state(guild, user)
            .and_then(|state| state.channel_id)
            .and_then(|channel| self.channels.get(&channel))
            .map_or(Permissions::NONE, |channel| self.allowed_in(channel));
        MemberPowers {
            kick: above && allowed.contains(Permissions::KICK_MEMBERS),
            ban: allowed.contains(Permissions::BAN_MEMBERS) && !own && !owner && (above || !member),
            time_out: above && !shielded && allowed.contains(Permissions::MODERATE_MEMBERS),
            nickname: if own {
                allowed.contains(Permissions::CHANGE_NICKNAME)
            } else {
                above && allowed.contains(Permissions::MANAGE_NICKNAMES)
            },
            roles: member && !self.assignable_roles(guild).is_empty(),
            mute: in_voice.contains(Permissions::MUTE_MEMBERS),
            deafen: in_voice.contains(Permissions::DEAFEN_MEMBERS),
            relocate: in_voice.contains(Permissions::MOVE_MEMBERS),
        }
    }

    pub fn server_powers(&self, guild: GuildId) -> ServerPowers {
        let allowed = self.guild_permissions(guild);
        let owns = self
            .guilds
            .get(&guild)
            .is_some_and(|info| info.owner_id.is_some() && info.owner_id == self.my_id());
        let edit = allowed.contains(Permissions::MANAGE_GUILD);
        ServerPowers {
            owns,
            invite: self.guilds.get(&guild).is_some_and(|info| {
                info.channels
                    .iter()
                    .filter_map(|id| self.channels.get(id))
                    .any(|channel| self.can_invite_to(channel))
            }),
            edit,
            invites: edit,
            bans: allowed.contains(Permissions::BAN_MEMBERS),
            roles: allowed.contains(Permissions::MANAGE_ROLES),
            channels: allowed.contains(Permissions::MANAGE_CHANNELS),
            delete: owns && self.me.as_ref().is_some_and(|me| !me.bot),
        }
    }

    pub fn channel_powers(&self, channel: &Channel) -> ChannelPowers {
        let allowed = self.allowed_in(channel);
        let settable = channel.guild_id.is_some() && !channel.kind.is_thread();
        ChannelPowers {
            edit: settable && allowed.contains(Permissions::MANAGE_CHANNELS),
            permissions: settable && allowed.contains(Permissions::MANAGE_ROLES),
        }
    }

    pub fn settable_permissions(&self, channel: &Channel) -> Permissions {
        let base = channel
            .guild_id
            .map_or(Permissions::NONE, |guild| self.guild_permissions(guild));
        if base == Permissions::ALL {
            return base;
        }
        let allowed = Permissions(base.0 | self.allowed_in(channel).0);
        Permissions(allowed.0 & !Permissions::MANAGE_ROLES.0)
    }

    pub fn can_invite_to(&self, channel: &Channel) -> bool {
        let invitable = matches!(
            channel.kind,
            ChannelKind::Text
                | ChannelKind::Voice
                | ChannelKind::Announcement
                | ChannelKind::Stage
                | ChannelKind::Forum
                | ChannelKind::Media
        );
        let allowed = self.allowed_in(channel);
        invitable
            && allowed.contains(Permissions::VIEW_CHANNEL)
            && allowed.contains(Permissions::CREATE_INVITE)
    }

    pub fn invite_channel(&self, guild: GuildId, open: Option<ChannelId>) -> Option<ChannelId> {
        let usable =
            |channel: &Channel| channel.guild_id == Some(guild) && self.can_invite_to(channel);
        open.filter(|open| self.channels.get(open).is_some_and(usable))
            .or_else(|| {
                self.channel_entries(guild)
                    .into_iter()
                    .map(|entry| entry.channel)
                    .find(|channel| usable(channel))
                    .map(|channel| channel.id)
            })
    }

    pub fn voice_destinations(&self, guild: GuildId, user: UserId) -> Vec<&Channel> {
        let here = self
            .voice_state(guild, user)
            .and_then(|state| state.channel_id);
        self.channel_entries(guild)
            .into_iter()
            .map(|entry| entry.channel)
            .filter(|channel| {
                matches!(channel.kind, ChannelKind::Voice | ChannelKind::Stage)
                    && Some(channel.id) != here
                    && self.allowed_in(channel).contains(Permissions::CONNECT)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
