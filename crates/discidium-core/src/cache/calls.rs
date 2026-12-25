use discidium_model::{CallDelete, CallUpdate, VoiceState};

use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OngoingCall {
    pub message: Option<MessageId>,
    pub ringing: BTreeMap<UserId, Option<UserId>>,
    pub unavailable: bool,
}

#[derive(Default)]
pub(super) struct Calls {
    ongoing: BTreeMap<ChannelId, OngoingCall>,
    ended: BTreeMap<ChannelId, MessageId>,
    voices: BTreeMap<UserId, VoiceState>,
}

fn same_session(one: &VoiceState, other: &VoiceState) -> bool {
    one.session_id.is_some() && one.session_id == other.session_id
}

impl Cache {
    pub fn call(&self, channel: ChannelId) -> Option<&OngoingCall> {
        self.calls.ongoing.get(&channel)
    }

    pub fn calls(&self) -> impl Iterator<Item = (ChannelId, &OngoingCall)> {
        self.calls
            .ongoing
            .iter()
            .map(|(channel, call)| (*channel, call))
    }

    pub fn is_ringing_me(&self, channel: ChannelId) -> bool {
        let (Some(me), Some(call)) = (&self.me, self.call(channel)) else {
            return false;
        };
        call.ringing
            .get(&me.id)
            .is_some_and(|caller| !caller.is_some_and(|caller| self.is_blocked(caller)))
            && !self
                .calls
                .voices
                .get(&me.id)
                .is_some_and(|state| state.channel_id == Some(channel))
    }

    pub fn can_call(&self, channel: &Channel) -> bool {
        if self.me.as_ref().is_none_or(|me| me.bot) {
            return false;
        }
        match (channel.kind, self.recipients(channel).as_slice()) {
            (ChannelKind::Dm, [only]) => !only.bot && !self.is_blocked(only.id),
            (ChannelKind::GroupDm, _) => true,
            _ => false,
        }
    }

    pub(crate) fn my_voice(&self, session: &str) -> Option<&VoiceState> {
        let me = self.me.as_ref()?.id;
        let mine = |state: &&VoiceState| {
            state.user_id == me && state.session_id.as_deref() == Some(session)
        };
        let in_call = self.calls.voices.get(&me).filter(mine);
        in_call.or_else(|| self.voice.values().find(mine))
    }

    pub(super) fn call_members(&self, channel: ChannelId) -> impl Iterator<Item = &VoiceState> {
        self.calls
            .voices
            .values()
            .filter(move |state| state.channel_id == Some(channel))
    }

    pub(super) fn update_call(&mut self, update: &CallUpdate) {
        let channel = update.channel_id;
        let over = self.calls.ended.get(&channel);
        if over.is_some_and(|ended| update.message_id.is_some_and(|message| message <= *ended)) {
            return;
        }
        self.calls.ongoing.insert(
            channel,
            OngoingCall {
                message: update.message_id,
                ringing: update.rings(),
                unavailable: false,
            },
        );
        for state in &update.voice_states {
            self.set_call_voice(state);
        }
    }

    pub(super) fn end_call(&mut self, delete: CallDelete) {
        let channel = delete.channel_id;
        if delete.is_outage() {
            if let Some(call) = self.calls.ongoing.get_mut(&channel) {
                call.unavailable = true;
                call.ringing.clear();
            }
            return;
        }
        if let Some(message) = self
            .calls
            .ongoing
            .get(&channel)
            .and_then(|call| call.message)
        {
            self.calls.ended.insert(channel, message);
        }
        self.forget_call(channel);
    }

    pub(super) fn forget_call(&mut self, channel: ChannelId) {
        self.calls.ongoing.remove(&channel);
        self.calls
            .voices
            .retain(|_, state| state.channel_id != Some(channel));
    }

    pub(super) fn set_call_voice(&mut self, state: &VoiceState) {
        let known = self.calls.voices.get(&state.user_id);
        if state.channel_id.is_some() {
            self.voice
                .retain(|_, other| other.user_id != state.user_id || !same_session(other, state));
            self.calls.voices.insert(state.user_id, state.clone());
        } else if known
            .is_some_and(|known| state.session_id.is_none() || same_session(known, state))
        {
            self.calls.voices.remove(&state.user_id);
        }
    }

    pub(super) fn left_call_for_server(&mut self, state: &VoiceState) {
        let known = self.calls.voices.get(&state.user_id);
        if state.channel_id.is_some() && known.is_some_and(|known| same_session(known, state)) {
            self.calls.voices.remove(&state.user_id);
        }
    }
}

#[cfg(test)]
mod tests;
