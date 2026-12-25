use std::cmp::Reverse;

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Up,
    Down,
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

    pub fn step_role(&self, guild: GuildId, role: RoleId, step: Step) -> Vec<(RoleId, i32)> {
        let mut order: Vec<&Role> = self
            .roles(guild)
            .into_iter()
            .filter(|role| role.id != guild.cast())
            .collect();
        let Some(from) = order.iter().position(|known| known.id == role) else {
            return Vec::new();
        };
        let to = match step {
            Step::Up => from.checked_sub(1),
            Step::Down => Some(from + 1),
        };
        let Some((to, other)) = to.and_then(|to| Some((to, *order.get(to)?))) else {
            return Vec::new();
        };
        let movable = [order.get(from).copied(), Some(other)]
            .into_iter()
            .flatten()
            .all(|role| self.can_manage_role(guild, role));
        if !movable {
            return Vec::new();
        }
        order.swap(from, to);
        order
            .into_iter()
            .rev()
            .zip(1..)
            .filter(|(role, position)| role.position != *position)
            .map(|(role, position)| (role.id, position))
            .collect()
    }
}

#[cfg(test)]
mod tests;
