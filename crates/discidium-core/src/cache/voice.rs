use discidium_model::VoiceState;

use super::*;

impl Cache {
    pub fn can_join(&self, channel: &Channel) -> bool {
        matches!(channel.kind, ChannelKind::Voice | ChannelKind::Stage)
            && self.permissions(channel).contains(Permissions::CONNECT)
    }

    pub fn stream_boost(&self, channel: ChannelId) -> u8 {
        self.channel(channel)
            .filter(|channel| !channel.kind.is_private())
            .and_then(|channel| channel.guild_id)
            .and_then(|guild| self.guild(guild))
            .map_or(0, |guild| guild.premium_tier)
    }

    pub fn voice_members(&self, channel: &Channel) -> Vec<&VoiceState> {
        let mut states: Vec<&VoiceState> = match channel.guild_id {
            Some(guild) => self
                .voice
                .range((guild, UserId::new(0))..=(guild, UserId::new(u64::MAX)))
                .map(|(_, state)| state)
                .filter(|state| state.channel_id == Some(channel.id))
                .collect(),
            None => self.call_members(channel.id).collect(),
        };
        states.sort_by_cached_key(|state| {
            let nickname = channel
                .guild_id
                .and_then(|guild| self.nickname(guild, state.user_id));
            let user = self.users.get(&state.user_id);
            let name = nickname.or_else(|| user.map(User::display_name));
            (!state.streaming(), name.map(str::to_lowercase))
        });
        states
    }

    pub fn in_voice(&self, channel: ChannelId) -> BTreeSet<UserId> {
        let channel = self.channel(channel);
        channel
            .into_iter()
            .flat_map(|channel| self.voice_members(channel))
            .map(|state| state.user_id)
            .collect()
    }

    pub fn voice_place(&self, channel: ChannelId) -> String {
        let Some(channel) = self.channel(channel) else {
            return String::new();
        };
        let label = self.channel_label(channel);
        let guild = channel.guild_id.and_then(|guild| self.guild(guild));
        match guild.and_then(|guild| guild.name.as_ref()) {
            Some(guild) => format!("{label} / {guild}"),
            None => label,
        }
    }

    pub(super) fn set_voice_state(&mut self, guild: GuildId, state: &VoiceState) {
        if let Some(member) = &state.member {
            self.remember_guild_member(guild, member);
        }
        if state.channel_id.is_some() {
            self.voice.insert((guild, state.user_id), state.clone());
        } else {
            self.voice.remove(&(guild, state.user_id));
        }
    }

    pub(super) fn reset_voice(&mut self, guild: &Guild) {
        self.voice.retain(|(id, _), _| *id != guild.id);
        for state in &guild.voice_states {
            self.set_voice_state(guild.id, state);
        }
    }
}

#[cfg(test)]
mod tests;
