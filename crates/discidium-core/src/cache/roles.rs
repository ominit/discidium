use std::cmp::Reverse;

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoleMove {
    Up,
    Down,
    Onto(RoleId),
}

impl Cache {
    pub fn roles(&self, guild: GuildId) -> Vec<&Role> {
        let mut roles: Vec<&Role> = self
            .guilds
            .get(&guild)
            .into_iter()
            .flat_map(|info| &info.roles)
            .collect();
        roles.sort_by_key(|role| {
            let everyone = role.id == guild.cast();
            (everyone, Reverse(role.position), role.id)
        });
        roles
    }

    pub fn role_positions(
        &self,
        guild: GuildId,
        role: RoleId,
        destination: RoleMove,
    ) -> Vec<(RoleId, i32)> {
        let mut roles = self.roles(guild);
        let index = |id| roles.iter().position(|known| known.id == id);
        let Some(from) = index(role) else {
            return Vec::new();
        };
        let to = match destination {
            RoleMove::Up => from.checked_sub(1),
            RoleMove::Down => Some(from + 1),
            RoleMove::Onto(id) => index(id),
        };
        let Some(to) = to.filter(|to| *to != from) else {
            return Vec::new();
        };
        let top = from.min(to);
        let bottom = from.max(to);
        let above = top.checked_sub(1).and_then(|i| roles.get(i).copied());
        let below = roles.get(bottom + 1).copied();
        let Some(span) = roles.get_mut(top..=bottom) else {
            return Vec::new();
        };
        if !span
            .first()
            .is_some_and(|highest| self.can_manage_role(guild, highest))
            || span
                .iter()
                .any(|role| role.managed || role.id == guild.cast())
        {
            return Vec::new();
        }
        let positions: Vec<_> = span.iter().map(|role| role.position).collect();
        if from < to {
            span.rotate_left(1);
        } else {
            span.rotate_right(1);
        }
        let mut places = Vec::new();
        let mut last = below.map_or(0, |role| role.position);
        for (role, slot) in span.iter().zip(positions).rev() {
            let Some(next) = last.checked_add(1) else {
                return Vec::new();
            };
            last = slot.max(next);
            if above.is_some_and(|higher| last >= higher.position) {
                return Vec::new();
            }
            if last != role.position {
                places.push((role.id, last));
            }
        }
        places
    }
}

#[cfg(test)]
mod tests;
