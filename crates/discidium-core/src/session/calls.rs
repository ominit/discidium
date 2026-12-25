use super::*;

const CALL_CONNECT: u8 = 13;
const RING: &str = "ring them";

#[derive(Default)]
pub(super) struct Lines {
    open: Mutex<Option<ChannelId>>,
    asked: Mutex<BTreeSet<ChannelId>>,
    to_ring: Mutex<Option<ChannelId>>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Lines {
    pub(super) fn forget_ring(&self, unless: Option<ChannelId>) {
        lock(&self.to_ring).take_if(|channel| Some(*channel) != unless);
    }
}

#[derive(serde::Deserialize)]
struct Eligibility {
    #[serde(default)]
    ringable: bool,
}

pub(super) fn observe(shared: &Arc<Shared>, event: &Event) {
    if let Event::Ready(_) | Event::Resumed = event {
        let open = *lock(&shared.calls.open);
        *lock(&shared.calls.asked) = open.into_iter().collect();
        if let Some(channel) = open {
            connect(shared, channel);
        }
    } else if let Event::CallCreate(call) = event {
        let channel = call.channel_id;
        if lock(&shared.calls.to_ring)
            .take_if(|wanted| *wanted == channel)
            .is_some()
        {
            let everyone = Endpoint::RingCall {
                channel,
                recipients: None,
            };
            tokio::spawn(Arc::clone(shared).request_or_report(everyone, RING));
        }
    }
}

fn connect(shared: &Shared, channel: ChannelId) {
    shared.send_raw(CALL_CONNECT, serde_json::json!({ "channel_id": channel }));
}

impl Session {
    pub fn ask_to_call(&self, channel: ChannelId) {
        if !self.capabilities().calls {
            return;
        }
        let direct = self
            .cache()
            .channel(channel)
            .is_some_and(|channel| channel.kind == ChannelKind::Dm);
        if !direct {
            self.shared.publish(&ClientEvent::CallAnswer {
                channel,
                answer: Ok(true),
            });
            return;
        }
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            let answer = match shared.request(Endpoint::GetCall { channel }).await {
                Ok(response) => response
                    .json::<Eligibility>()
                    .map(|eligibility| eligibility.ringable)
                    .map_err(|error| CallRefusal::Failed(error.to_string())),
                Err(Error::Http(discidium_http::Error::Api { status: 403, .. })) => {
                    Err(CallRefusal::NotAllowed)
                }
                Err(error) => Err(CallRefusal::Failed(error.to_string())),
            };
            shared.publish(&ClientEvent::CallAnswer { channel, answer });
        });
    }

    pub fn ring_when_connected(&self, channel: ChannelId) {
        *lock(&self.shared.calls.to_ring) = Some(channel);
    }

    pub fn ring(&self, channel: ChannelId, user: UserId) {
        let endpoint = Endpoint::RingCall {
            channel,
            recipients: Some(vec![user]),
        };
        self.background_request(endpoint, RING);
    }

    pub fn stop_ringing(&self, channel: ChannelId, user: UserId) {
        let endpoint = Endpoint::StopRinging {
            channel,
            recipients: Some(vec![user]),
        };
        self.background_request(endpoint, "stop ringing them");
    }

    pub fn decline_call(&self, channel: ChannelId) {
        let endpoint = Endpoint::StopRinging {
            channel,
            recipients: None,
        };
        self.background_request(endpoint, "decline the call");
    }

    pub fn find_call(&self, channel: ChannelId) {
        let private = self.has_calls(channel);
        *lock(&self.shared.calls.open) = private.then_some(channel);
        self.look_for_call(channel);
    }

    pub fn look_for_call(&self, channel: ChannelId) {
        if self.has_calls(channel)
            && self.cache().call(channel).is_none()
            && lock(&self.shared.calls.asked).insert(channel)
        {
            connect(&self.shared, channel);
        }
    }

    fn has_calls(&self, channel: ChannelId) -> bool {
        self.capabilities().calls
            && self
                .cache()
                .channel(channel)
                .is_some_and(|channel| channel.kind.is_private())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallRefusal {
    NotAllowed,
    Failed(String),
}

#[cfg(test)]
mod tests;
