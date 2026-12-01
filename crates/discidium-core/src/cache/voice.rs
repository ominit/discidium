use discidium_model::VoiceState;

use super::*;

impl Cache {
    pub fn voice_members(&self, channel: &Channel) -> Vec<&VoiceState> {
        let Some(guild) = channel.guild_id else {
            return Vec::new();
        };
        let mut states: Vec<&VoiceState> = self
            .voice
            .range((guild, UserId::new(0))..=(guild, UserId::new(u64::MAX)))
            .map(|(_, state)| state)
            .filter(|state| state.channel_id == Some(channel.id))
            .collect();
        states.sort_by_cached_key(|state| {
            self.users
                .get(&state.user_id)
                .map(|user| user.display_name().to_lowercase())
        });
        states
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
