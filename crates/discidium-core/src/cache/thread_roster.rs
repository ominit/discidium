use discidium_model::gateway::{ThreadMemberListUpdate, ThreadMembersUpdate, ThreadParticipant};

use super::*;

pub(super) struct ThreadRoster {
    pub(super) guild: GuildId,
    pub(super) thread: ChannelId,
    pub(super) users: BTreeSet<UserId>,
    pub(super) list: members::MemberList,
}

impl Cache {
    pub(crate) fn watch_member_channel(
        &mut self,
        guild: GuildId,
        channel: ChannelId,
    ) -> (bool, Option<GuildId>) {
        let thread = self
            .channel(channel)
            .is_some_and(|info| info.kind.is_thread() && info.guild_id == Some(guild));
        let previous = self.thread_roster.as_ref().map(|roster| roster.guild);
        if !thread {
            self.thread_roster = None;
            self.member_channels.insert(guild, channel);
        } else if self
            .thread_roster
            .as_ref()
            .is_none_or(|roster| roster.thread != channel)
        {
            self.thread_roster = Some(ThreadRoster {
                guild,
                thread: channel,
                users: BTreeSet::new(),
                list: members::MemberList::default(),
            });
        }
        (thread, previous)
    }

    pub(crate) fn stop_watching_thread(&mut self) -> Option<GuildId> {
        self.thread_roster.take().map(|roster| roster.guild)
    }

    pub(super) fn sync_thread_roster(&mut self, update: &ThreadMemberListUpdate) {
        let Some(roster) = &mut self.thread_roster else {
            return;
        };
        if roster.thread != update.thread_id || roster.guild != update.guild_id {
            return;
        }
        roster.users.clear();
        self.add_participants(update.guild_id, &update.members);
    }

    pub(super) fn update_thread_roster(&mut self, update: &ThreadMembersUpdate) {
        let Some(roster) = &mut self.thread_roster else {
            return;
        };
        if roster.thread != update.id || update.guild_id.is_some_and(|id| id != roster.guild) {
            return;
        }
        let guild = roster.guild;
        for id in &update.removed_member_ids {
            roster.users.remove(id);
        }
        self.add_participants(guild, &update.added_members);
    }

    fn add_participants(&mut self, guild: GuildId, people: &[ThreadParticipant]) {
        if let Some(roster) = &mut self.thread_roster {
            roster
                .users
                .extend(people.iter().map(|person| person.user_id));
        }
        for person in people {
            if let Some(member) = &person.member {
                self.remember_guild_member(guild, member);
            }
            if let Some(presence) = &person.presence {
                self.merge_presence(person.user_id, Some(guild), presence);
            }
        }
        self.build_member_list(guild);
    }
}
