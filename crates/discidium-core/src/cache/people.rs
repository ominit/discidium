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

    pub fn known_members(&self) -> usize {
        self.guild_members.len()
    }
}
