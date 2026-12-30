use discidium_model::{MergedPresences, PartialPresence};

use super::*;

impl Cache {
    pub(super) fn remember_merged_presences(&mut self, merged: &MergedPresences) {
        for (index, group) in merged.guilds.iter().enumerate() {
            self.remember_presences(group, self.guild_order.get(index).copied());
        }
        self.remember_presences(&merged.friends, None);
    }

    pub(super) fn remember_presences(
        &mut self,
        presences: &[PartialPresence],
        guild: Option<GuildId>,
    ) {
        for presence in presences {
            if let Some(user) = presence.id() {
                self.merge_presence(user, guild, presence);
            }
        }
    }

    pub(super) fn merge_presence(
        &mut self,
        user: UserId,
        guild: Option<GuildId>,
        update: &PartialPresence,
    ) {
        if self.me().is_some_and(|me| me.id == user && !me.bot)
            && let Some(activities) = &update.activities
        {
            self.update_own_activities(activities.iter().cloned());
        }
        let devices = update.client_status.as_ref().map(|devices| {
            if *devices == ClientStatus::default() {
                self.session_devices(user).unwrap_or(devices).clone()
            } else {
                devices.clone()
            }
        });
        let current = self.presences.entry(user).or_insert_with(|| Presence {
            user: PresenceUser { id: user },
            status: Status::Unknown,
            client_status: ClientStatus::default(),
            activities: Vec::new(),
            guild_id: guild,
        });
        current.guild_id = update.guild_id.or(guild).or(current.guild_id);
        if let Some(status) = update.status {
            current.status = status;
        } else if matches!(current.status, Status::Offline | Status::Invisible)
            && devices.as_ref().is_some_and(ClientStatus::any_active)
        {
            current.status = Status::Unknown;
        }
        if matches!(current.status, Status::Offline | Status::Invisible) {
            current.client_status = ClientStatus::default();
            current.activities.clear();
            return;
        }
        if let Some(devices) = devices {
            current.client_status = devices;
        }
        if let Some(activities) = &update.activities {
            current.activities.clone_from(activities);
        }
    }
}

#[cfg(test)]
mod tests;
