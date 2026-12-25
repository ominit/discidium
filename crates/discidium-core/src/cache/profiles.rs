use discidium_model::{Profile, ProfileMember, ProfileText};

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

impl Cache {
    fn own_profile(&mut self, guild: Option<GuildId>) -> Option<&mut Profile> {
        let me = self.me.as_ref()?.id;
        self.version = self.version.wrapping_add(1);
        let known = self
            .profiles
            .0
            .entry((me, guild))
            .or_insert_with(|| (Instant::now(), None));
        Some(known.1.get_or_insert_default())
    }

    pub(crate) fn set_own_profile_text(&mut self, guild: Option<GuildId>, text: ProfileText) {
        if guild.is_none()
            && let Some(me) = &mut self.me
        {
            me.banner.clone_from(&text.banner);
            me.accent_color = text.accent_color;
        }
        if let Some(profile) = self.own_profile(guild) {
            let kept = match guild {
                Some(_) => &mut profile.guild_member_profile,
                None => &mut profile.user_profile,
            };
            *kept = Some(text);
        }
    }

    pub(crate) fn set_own_member_pictures(&mut self, guild: GuildId, member: ProfileMember) {
        if let Some(profile) = self.own_profile(Some(guild)) {
            profile.guild_member = Some(member);
        }
    }
}
