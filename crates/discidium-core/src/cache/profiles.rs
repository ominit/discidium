use discidium_model::Profile;

use super::*;

const FRESH_FOR: Duration = Duration::from_mins(1);

#[derive(Default)]
pub(super) struct Profiles(BTreeMap<(UserId, Option<GuildId>), (Instant, Option<Profile>)>);

impl Cache {
    pub fn profile(&self, user: UserId, guild: Option<GuildId>) -> Option<&Profile> {
        self.profiles.0.get(&(user, guild))?.1.as_ref()
    }

    pub fn start_profile(&mut self, user: UserId, guild: Option<GuildId>, now: Instant) -> bool {
        let entry = self.profiles.0.entry((user, guild));
        match entry {
            std::collections::btree_map::Entry::Occupied(mut known) => {
                let stale = now.saturating_duration_since(known.get().0) >= FRESH_FOR;
                if stale {
                    known.get_mut().0 = now;
                }
                stale
            }
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert((now, None));
                true
            }
        }
    }

    pub fn set_profile(&mut self, user: UserId, guild: Option<GuildId>, profile: Profile) {
        self.version = self.version.wrapping_add(1);
        if let Some(known) = self.profiles.0.get_mut(&(user, guild)) {
            known.1 = Some(profile);
        }
    }
}
