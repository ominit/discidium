use std::collections::BTreeSet;

use discidium_audio::Ring;
use discidium_core::CallRefusal;
use discidium_core::model::{ChannelKind, UserId};

use super::*;
use crate::snapshot::Person;

const ALONE: Duration = Duration::from_mins(3);

type Line = (SessionId, ChannelId);
type CallKey = (SessionId, ChannelId, Option<MessageId>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Incoming {
    pub session: SessionId,
    pub channel: ChannelId,
    pub caller: Option<Person>,
    pub place: Option<String>,
    pub notice: String,
    message: Option<MessageId>,
}

#[derive(Default)]
pub struct Ringing {
    pub incoming: Vec<Incoming>,
    pub(super) asking: Option<Line>,
    pub(super) sound: Option<Ring>,
    declined: BTreeSet<CallKey>,
    pub(super) alone: Option<(Line, Instant)>,
}

impl Incoming {
    const fn line(&self) -> Line {
        (self.session, self.channel)
    }

    const fn key(&self) -> CallKey {
        (self.session, self.channel, self.message)
    }

    pub fn title(&self) -> &str {
        match (&self.caller, &self.place) {
            (Some(caller), _) => &caller.name,
            (None, Some(place)) => place,
            (None, None) => "Someone",
        }
    }

    pub fn detail(&self) -> String {
        match (&self.caller, &self.place) {
            (Some(_), Some(place)) => format!("Incoming call in {place}"),
            _ => "Incoming call".to_owned(),
        }
    }
}

fn describe(cache: &Cache, key: CallKey, before: &[Incoming]) -> Option<Incoming> {
    let (session, channel, message) = key;
    let known = cache.channel(channel)?;
    let call = cache.call(channel).filter(|call| call.message == message)?;
    let me = cache.me()?.id;
    let direct = known.kind == ChannelKind::Dm;
    let caller = call.ringing.get(&me).copied().flatten().or_else(|| {
        let recipients = cache.recipients(known);
        recipients.first().filter(|_| direct).map(|user| user.id)
    });
    let notice = before
        .iter()
        .find(|previous| previous.key() == key)
        .map_or_else(
            || format!("call-{:x}", fastrand::u128(..)),
            |previous| previous.notice.clone(),
        );
    Some(Incoming {
        session,
        channel,
        caller: caller
            .and_then(|caller| cache.user(caller))
            .map(Person::new),
        place: (!direct).then(|| cache.channel_label(known)),
        message,
        notice,
    })
}

impl State {
    fn ringing_calls(&self) -> Vec<CallKey> {
        self.everyone()
            .filter(|client| client.connection == ConnectionState::Connected)
            .flat_map(|client| {
                let id = client.session.id();
                let current = client.session.call().map(|call| call.channel);
                let cache = client.session.cache();
                cache
                    .calls()
                    .filter(|(channel, _)| {
                        Some(*channel) != current && cache.is_ringing_me(*channel)
                    })
                    .map(|(channel, call)| (id, channel, call.message))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    fn may_ring(&self, key: CallKey) -> Option<Incoming> {
        let (session, channel, _) = key;
        let client = self
            .everyone()
            .find(|client| client.session.id() == session)?;
        if self.plugins.silences_notifications() || client.is_undisturbed() {
            return None;
        }
        let cache = client.session.cache();
        if cache.is_channel_muted(channel) {
            return None;
        }
        let incoming = describe(&cache, key, &self.voice.calls.incoming);
        drop(cache);
        incoming
    }

    pub(super) fn follow_calls(&mut self, tx: &mut Tx) -> bool {
        let ringing = self.ringing_calls();
        self.voice
            .calls
            .declined
            .retain(|key| ringing.contains(key));
        let incoming: Vec<Incoming> = ringing
            .into_iter()
            .filter(|key| !self.voice.calls.declined.contains(key))
            .filter_map(|key| self.may_ring(key))
            .collect();
        let changed = incoming != self.voice.calls.incoming;
        if changed {
            self.announce_calls(&incoming);
            self.voice.calls.incoming = incoming;
        }
        self.ring_or_stop();
        self.leave_when_alone(tx) || changed
    }

    fn announce_calls(&self, incoming: &[Incoming]) {
        if !self.backend.notifications {
            return;
        }
        let before = &self.voice.calls.incoming;
        let lacks =
            |calls: &[Incoming], notice: &str| calls.iter().all(|call| call.notice != notice);
        for over in before.iter().filter(|call| lacks(incoming, &call.notice)) {
            notify::withdraw(over.notice.clone());
        }
        if self.focused || !self.settings.desktop_notifications {
            return;
        }
        for new in incoming.iter().filter(|call| lacks(before, &call.notice)) {
            let portrait = new
                .caller
                .as_ref()
                .and_then(|caller| caller.avatar.as_deref())
                .and_then(|url| self.images.get(url));
            notify::post(
                notify::incoming(new),
                portrait,
                self.windows.id,
                new.session,
            );
        }
    }

    pub(super) fn end_ring(&mut self, session: SessionId, channel: ChannelId) {
        let calls = &mut self.voice.calls;
        calls
            .declined
            .retain(|&(id, ch, _)| (id, ch) != (session, channel));
        if let Some(index) = calls
            .incoming
            .iter()
            .position(|call| call.line() == (session, channel))
        {
            let ended = calls.incoming.remove(index);
            if self.backend.notifications {
                notify::withdraw(ended.notice);
            }
        }
    }

    pub(super) fn call_action(&mut self, notice: &str, action: notify::CallAction) {
        let calls = &self.voice.calls;
        let Some(call) = calls.incoming.iter().find(|call| call.notice == notice) else {
            return;
        };
        let key = call.key();
        if calls.declined.contains(&key)
            || !self.ringing_calls().contains(&key)
            || self.may_ring(key).is_none()
        {
            return;
        }
        match action {
            notify::CallAction::Accept => self.accept_call(call.session, call.channel),
            notify::CallAction::Decline => self.decline_call(call.session, call.channel),
        }
    }

    fn is_waiting_for_an_answer(&self) -> bool {
        self.call().is_some_and(|(client, call)| {
            let cache = client.session.cache();
            cache
                .call(call.channel)
                .is_some_and(|known| !known.ringing.is_empty())
                && cache.in_voice(call.channel).len() < 2
        })
    }

    fn ring_or_stop(&mut self) {
        let wanted = if !self.settings.voice.sounds {
            None
        } else if !self.voice.calls.incoming.is_empty() {
            Some(Ring::Incoming)
        } else {
            self.is_waiting_for_an_answer().then_some(Ring::Outgoing)
        };
        self.ring(wanted);
    }

    fn alone_in_dm(&self) -> Option<Line> {
        let (client, call) = self.call()?;
        if call.guild.is_some() || client.connection != ConnectionState::Connected {
            return None;
        }
        let cache = client.session.cache();
        let alone = cache
            .channel(call.channel)
            .is_some_and(|channel| channel.kind == ChannelKind::Dm)
            && cache.in_voice(call.channel).len() <= 1;
        drop(cache);
        alone.then_some((client.session.id(), call.channel))
    }

    fn leave_when_alone(&mut self, tx: &mut Tx) -> bool {
        let Some(line) = self.alone_in_dm() else {
            self.voice.calls.alone = None;
            return false;
        };
        let (previous, since) = self
            .voice
            .calls
            .alone
            .get_or_insert_with(|| (line, Instant::now()));
        if *previous != line {
            *previous = line;
            *since = Instant::now();
        }
        let left = ALONE.saturating_sub(since.elapsed());
        if !left.is_zero() {
            tx.wake_after(left);
            return false;
        }
        self.leave_voice();
        if let Some(client) = self.client_mut() {
            client.notice =
                Some("You left the call after being alone in it for 3 minutes.".to_owned());
        }
        true
    }

    pub fn is_calling(&self, channel: ChannelId) -> bool {
        let here = self.client().map(|client| client.session.id());
        self.voice
            .calls
            .asking
            .is_some_and(|asking| Some(asking) == here.map(|here| (here, channel)))
    }

    pub fn start_call(&mut self, channel: ChannelId) {
        if self.is_calling(channel) {
            return;
        }
        let Some(session) = self.client().map(|client| client.session.clone()) else {
            return;
        };
        let cache = session.cache();
        let going_on = cache.call(channel).is_some();
        let allowed = cache
            .channel(channel)
            .is_some_and(|channel| cache.can_call(channel));
        drop(cache);
        if going_on {
            self.enter_voice(channel);
        } else if allowed {
            self.voice.calls.asking = Some((session.id(), channel));
            session.ask_to_call(channel);
        }
    }

    pub(super) fn answer_to_calling(
        &mut self,
        session: SessionId,
        channel: ChannelId,
        answer: &Result<bool, CallRefusal>,
    ) {
        if self
            .voice
            .calls
            .asking
            .take_if(|asking| *asking == (session, channel))
            .is_none()
        {
            return;
        }
        let Some(client) = self
            .client_mut()
            .filter(|client| client.session.id() == session)
        else {
            return;
        };
        let cache = client.session.cache();
        let going_on = cache.call(channel).is_some();
        let name = cache
            .channel(channel)
            .map(|channel| cache.channel_label(channel));
        drop(cache);
        match answer {
            Ok(ringable) => {
                if *ringable && !going_on {
                    client.session.ring_when_connected(channel);
                }
                self.enter_voice(channel);
            }
            Err(CallRefusal::NotAllowed) => {
                client.notice = Some(format!(
                    "You can't call {} because you aren't friends.",
                    name.unwrap_or_else(|| "them".to_owned())
                ));
            }
            Err(CallRefusal::Failed(error)) => {
                client.notice = Some(format!("Couldn't start the call: {error}"));
            }
        }
    }

    pub fn accept_call(&mut self, session: SessionId, channel: ChannelId) {
        let here = |state: &Self| {
            state
                .client()
                .is_some_and(|client| client.session.id() == session)
        };
        if !here(self) && self.behind.is_some() {
            self.cancel_add_account();
        }
        if here(self) {
            self.open_direct(channel);
            self.enter_voice(channel);
        }
    }

    pub fn decline_call(&mut self, session: SessionId, channel: ChannelId) {
        let Some(client) = self
            .everyone()
            .find(|client| client.session.id() == session)
        else {
            return;
        };
        let message = client
            .session
            .cache()
            .call(channel)
            .and_then(|call| call.message);
        client.session.decline_call(channel);
        self.voice
            .calls
            .declined
            .insert((session, channel, message));
    }

    pub fn ring_person(&mut self, channel: ChannelId, user: UserId) {
        if let Some(client) = self.client() {
            client.session.ring(channel, user);
        }
    }

    pub fn stop_ringing_person(&mut self, channel: ChannelId, user: UserId) {
        if let Some(client) = self.client() {
            client.session.stop_ringing(channel, user);
        }
    }

    pub(super) fn call_faces(&self) -> impl Iterator<Item = String> {
        let callers = self.voice.calls.incoming.iter();
        let callers = callers.filter_map(|call| call.caller.as_ref()?.avatar.clone());
        let shown = self.client().and_then(|client| {
            let call = client.snapshot.channel.as_ref()?.call.as_ref()?;
            Some(call.people.iter().chain(&call.ringing).chain(&call.away))
        });
        let shown = shown.into_iter().flatten();
        callers.chain(shown.filter_map(|user| user.avatar.clone()))
    }

    pub fn incoming_elsewhere(&self) -> impl Iterator<Item = &Incoming> {
        let shown = self
            .client()
            .filter(|client| client.settings.is_none())
            .and_then(|client| Some((client.session.id(), client.channel?)));
        self.voice
            .calls
            .incoming
            .iter()
            .filter(move |call| Some(call.line()) != shown)
    }
}
