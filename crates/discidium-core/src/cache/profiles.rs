use discidium_model::{Profile, ProfileMember, ProfileText};
use serde::{Deserialize, Serialize};

use super::*;

const FRESH_FOR: Duration = Duration::from_mins(1);

#[derive(Default)]
struct Known {
    asked: Option<Instant>,
    loading: bool,
    shared_as_of: Option<Instant>,
    profile: Option<Profile>,
}

#[derive(Default)]
pub(super) struct Profiles(BTreeMap<(UserId, Option<GuildId>), Known>);

#[derive(Serialize, Deserialize)]
pub(super) struct SavedProfiles(Vec<(UserId, Option<GuildId>, Profile)>);

impl SavedProfiles {
    pub(super) fn restore(self) -> Profiles {
        let mut profiles = Profiles::default();
        for (user, guild, profile) in self.0 {
            profiles.0.entry((user, guild)).or_default().profile = Some(profile);
        }
        profiles
    }
}

fn without_server(profile: &Profile) -> Profile {
    Profile {
        user: profile.user.clone(),
        user_profile: profile.user_profile.clone(),
        guild_member_profile: None,
        guild_member: None,
        badges: profile.badges.clone(),
        mutual_guilds: profile.mutual_guilds.clone(),
        mutual_friends: profile.mutual_friends.clone(),
        connected_accounts: profile.connected_accounts.clone(),
    }
}

impl Profiles {
    pub(super) fn saved(&self) -> SavedProfiles {
        SavedProfiles(
            self.0
                .iter()
                .filter_map(|(&(user, guild), known)| Some((user, guild, known.profile.clone()?)))
                .collect(),
        )
    }

    fn of(&mut self, user: UserId) -> impl Iterator<Item = &mut Known> {
        self.0
            .range_mut((user, None)..=(user, Some(GuildId::new(u64::MAX))))
            .map(|(_, known)| known)
    }

    fn entry(&mut self, user: UserId, guild: Option<GuildId>) -> &mut Known {
        let key = (user, guild);
        if self.0.get(&key).is_none_or(|known| known.profile.is_none()) {
            let elsewhere = self.of(user).find_map(|known| {
                let shared = without_server(known.profile.as_ref()?);
                Some((known.shared_as_of, shared))
            });
            if let Some((as_of, shared)) = elsewhere {
                let known = self.0.entry(key).or_default();
                known.shared_as_of = as_of;
                known.profile = Some(shared);
                return known;
            }
        }
        self.0.entry(key).or_default()
    }

    fn asked_at(
        &mut self,
        user: UserId,
        guild: Option<GuildId>,
        asked: Instant,
    ) -> Option<&mut Known> {
        let known = self.0.get_mut(&(user, guild))?;
        (known.asked == Some(asked)).then_some(known)
    }

    fn share(&mut self, user: UserId, from: &Profile, as_of: Instant) {
        for known in self.of(user) {
            if known.shared_as_of > Some(as_of) {
                continue;
            }
            let here = known.profile.take().unwrap_or_default();
            known.shared_as_of = Some(as_of);
            known.profile = Some(Profile {
                guild_member_profile: here.guild_member_profile,
                guild_member: here.guild_member,
                ..without_server(from)
            });
        }
    }

    pub(super) fn after_reconnect(mut self) -> Self {
        for known in self.0.values_mut().filter(|known| !known.loading) {
            known.asked = None;
        }
        self
    }

    pub(super) fn account_changed(&mut self, me: UserId) {
        for known in self.of(me) {
            known.asked = None;
        }
    }

    pub(super) fn left_server(&mut self, user: UserId, guild: GuildId) {
        if let Some(known) = self.0.get_mut(&(user, Some(guild))) {
            known.asked = None;
            known.profile = known.profile.as_ref().map(without_server);
        }
        for profile in self.of(user).filter_map(|known| known.profile.as_mut()) {
            profile.mutual_guilds.retain(|mutual| mutual.id != guild);
        }
    }

    pub(super) fn forget_server(&mut self, guild: GuildId) {
        self.0.retain(|(_, place), _| *place != Some(guild));
        for profile in self
            .0
            .values_mut()
            .filter_map(|known| known.profile.as_mut())
        {
            profile.mutual_guilds.retain(|mutual| mutual.id != guild);
        }
    }

    pub(super) fn unfriended(&mut self, friend: UserId) {
        let known = self.0.values_mut();
        for profile in known.filter_map(|known| known.profile.as_mut()) {
            profile.mutual_friends.retain(|mutual| mutual.id != friend);
        }
    }
}

impl Cache {
    pub fn profile(&self, user: UserId, guild: Option<GuildId>) -> Option<&Profile> {
        self.profiles.0.get(&(user, guild))?.profile.as_ref()
    }

    pub fn start_profile(&mut self, user: UserId, guild: Option<GuildId>, now: Instant) -> bool {
        let known = self.profiles.entry(user, guild);
        let fresh = known
            .asked
            .is_some_and(|asked| now.saturating_duration_since(asked) < FRESH_FOR);
        if !fresh {
            known.asked = Some(now);
            known.loading = true;
        }
        !fresh
    }

    pub fn set_profile(
        &mut self,
        user: UserId,
        guild: Option<GuildId>,
        mut profile: Profile,
        asked: Instant,
    ) {
        let Some(known) = self.profiles.asked_at(user, guild, asked) else {
            return;
        };
        known.loading = false;
        let here = known.profile.get_or_insert_default();
        here.guild_member_profile = profile.guild_member_profile.take();
        here.guild_member = profile.guild_member.take();
        self.profiles.share(user, &profile, asked);
        self.version = self.version.wrapping_add(1);
    }

    pub(crate) fn profile_failed(&mut self, user: UserId, guild: Option<GuildId>, asked: Instant) {
        if let Some(known) = self.profiles.asked_at(user, guild, asked) {
            known.asked = None;
            known.loading = false;
        }
    }

    pub(crate) fn profile_denied(&mut self, user: UserId, guild: Option<GuildId>, asked: Instant) {
        if self.profiles.asked_at(user, guild, asked).is_none() {
            return;
        }
        self.version = self.version.wrapping_add(1);
        for known in self.profiles.of(user) {
            *known = Known::default();
        }
        self.profiles.entry(user, guild).asked = Some(asked);
    }
}

impl Cache {
    fn own_profile(&mut self, guild: Option<GuildId>) -> Option<(UserId, &mut Profile)> {
        let me = self.me.as_ref()?.id;
        self.version = self.version.wrapping_add(1);
        let known = self.profiles.entry(me, guild);
        if std::mem::take(&mut known.loading) {
            known.asked = None;
        }
        Some((me, known.profile.get_or_insert_default()))
    }

    pub(crate) fn set_own_profile_text(&mut self, guild: Option<GuildId>, text: ProfileText) {
        if guild.is_none()
            && let Some(me) = &mut self.me
        {
            me.banner.clone_from(&text.banner);
            me.accent_color = text.accent_color;
        }
        let Some((me, profile)) = self.own_profile(guild) else {
            return;
        };
        if guild.is_some() {
            profile.guild_member_profile = Some(text);
            return;
        }
        profile.user_profile = Some(text);
        let shared = without_server(profile);
        self.profiles.share(me, &shared, Instant::now());
    }

    pub(crate) fn set_own_member_pictures(&mut self, guild: GuildId, member: ProfileMember) {
        if let Some((_, profile)) = self.own_profile(Some(guild)) {
            profile.guild_member = Some(member);
        }
    }
}

#[cfg(test)]
mod tests;
