use discidium_model::RelationshipKind;

use super::*;

impl Cache {
    pub fn people(&self) -> impl Iterator<Item = (&User, Option<&str>)> {
        let me = self.me.as_ref();
        let from_bot = me.is_some_and(|me| me.bot);
        let friends = self
            .relationships()
            .into_iter()
            .filter(|(_, kind)| *kind == RelationshipKind::Friend)
            .map(|(user, _)| (user, None));
        let members = self.guild_members.iter().filter_map(|((_, id), member)| {
            let nick = member.nick.as_deref().filter(|nick| !nick.is_empty());
            Some((self.users.get(id)?, nick))
        });
        friends.chain(members).filter(move |(user, _)| {
            me.is_none_or(|me| me.id != user.id)
                && !(from_bot && user.bot)
                && !self.is_blocked(user.id)
        })
    }

    pub fn guilds_with(&self, user: UserId) -> impl Iterator<Item = &GuildInfo> {
        self.guilds()
            .filter(move |guild| self.guild_members.contains_key(&(guild.id, user)))
    }

    pub fn knows_every_member(&self) -> bool {
        self.guilds().all(|guild| self.knows_everyone_in(guild.id))
    }

    pub fn known_members(&self) -> usize {
        self.guild_members.len()
    }

    pub fn known_channels(&self) -> usize {
        self.channels.len()
    }
}

impl Cache {
    pub fn members_named(&self, guild: GuildId, query: &str) -> Vec<UserId> {
        let query = query.to_lowercase();
        self.guild_members
            .range((guild, UserId::new(0))..=(guild, UserId::new(u64::MAX)))
            .filter(|((_, id), member)| {
                let nick = member.nick.as_deref().unwrap_or_default();
                self.users.get(id).is_some_and(|user| {
                    [nick, &user.username, user.display_name()]
                        .iter()
                        .any(|name| name.to_lowercase().contains(&query))
                })
            })
            .map(|((_, id), _)| *id)
            .collect()
    }
}
