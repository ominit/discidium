use discidium_core::model::{Message, VoiceState};

use super::system::Part;
use super::*;
use crate::format::lasted;

pub(super) const CALL: u8 = 3;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CallView {
    pub people: Vec<VoiceUser>,
    pub ringing: Vec<VoiceUser>,
    pub away: Vec<VoiceUser>,
    pub ringing_me: bool,
    pub unavailable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallMark {
    pub people: usize,
    pub ringing_me: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CallAction {
    Join,
    CallBack,
}

pub(super) fn voice_user(
    cache: &Cache,
    guild: Option<GuildId>,
    id: UserId,
    state: Option<&VoiceState>,
) -> VoiceUser {
    let user = cache.user(id);
    let name = guild
        .and_then(|guild| cache.nickname(guild, id))
        .or_else(|| user.map(User::display_name))
        .unwrap_or("someone")
        .to_owned();
    VoiceUser {
        id,
        initials: initials(&name),
        name,
        avatar: user.and_then(|user| user.avatar_url(AVATAR_SIZE)),
        portrait: user.and_then(|user| user.avatar_url(PORTRAIT_SIZE)),
        muted: state.is_some_and(VoiceState::muted),
        deafened: state.is_some_and(VoiceState::deafened),
        streaming: state.is_some_and(VoiceState::streaming),
        camera: state.is_some_and(|state| state.self_video),
    }
}

pub(super) fn call_view(cache: &Cache, channel: &Channel) -> Option<CallView> {
    let call = cache.call(channel.id)?;
    let me = cache.me()?;
    let present = cache.voice_members(channel);
    let absent = |id: &UserId| *id != me.id && present.iter().all(|state| state.user_id != *id);
    let person = |id| voice_user(cache, None, id, None);
    Some(CallView {
        ringing: call
            .ringing
            .keys()
            .copied()
            .filter(absent)
            .map(person)
            .collect(),
        away: cache
            .recipients(channel)
            .into_iter()
            .map(|user| user.id)
            .filter(|id| absent(id) && !call.ringing.contains_key(id))
            .map(person)
            .collect(),
        ringing_me: cache.is_ringing_me(channel.id),
        unavailable: call.unavailable,
        people: present
            .into_iter()
            .map(|state| voice_user(cache, None, state.user_id, Some(state)))
            .collect(),
    })
}

pub(super) fn call_mark(cache: &Cache, channel: &Channel) -> Option<CallMark> {
    cache.call(channel.id).map(|_| CallMark {
        people: cache.voice_members(channel).len(),
        ringing_me: cache.is_ringing_me(channel.id),
    })
}

fn is_active(cache: &Cache, message: &Message) -> bool {
    cache
        .call(message.channel_id)
        .is_some_and(|call| call.message == Some(message.id))
}

fn is_missed(cache: &Cache, message: &Message) -> bool {
    let me = cache.me().map(|me| me.id);
    message.call.as_ref().is_some_and(|call| {
        call.ended_timestamp.is_some() && me.is_some_and(|me| !call.participants.contains(&me))
    })
}

pub(super) fn action(cache: &Cache, channel: &Channel, message: &Message) -> Option<CallAction> {
    if message.kind != CALL || !cache.can_call(channel) {
        return None;
    }
    if is_active(cache, message) {
        let inside = cache
            .me()
            .is_some_and(|me| cache.in_voice(channel.id).contains(&me.id));
        return (!inside).then_some(CallAction::Join);
    }
    is_missed(cache, message).then_some(CallAction::CallBack)
}

pub(super) fn parts<'a>(cache: &Cache, message: &'a Message) -> (SystemKind, Vec<Part<'a>>) {
    use Part::{Owned, Person, Text};

    let author = Person(&message.author);
    let started =
        parse_timestamp_ms(&message.timestamp).unwrap_or_else(|| message.id.timestamp_ms());
    let ended = message
        .call
        .as_ref()
        .filter(|_| !is_active(cache, message))
        .and_then(|call| parse_timestamp_ms(call.ended_timestamp.as_deref()?));
    let length = ended.map(|ended| lasted(ended.saturating_sub(started)));
    if !is_active(cache, message) && is_missed(cache, message) {
        let rest = length.map_or_else(
            || ".".to_owned(),
            |length| format!(" that lasted {length}."),
        );
        return (
            SystemKind::MissedCall,
            vec![Text("You missed a call from "), author, Owned(rest)],
        );
    }
    let rest = length.map_or_else(
        || " started a call.".to_owned(),
        |length| format!(" started a call that lasted {length}."),
    );
    (SystemKind::Call, vec![author, Owned(rest)])
}

#[cfg(test)]
mod tests;
