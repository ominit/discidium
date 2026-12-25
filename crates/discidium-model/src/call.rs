use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{ChannelId, MessageId, UserId, VoiceState};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct CallUpdate {
    pub channel_id: ChannelId,
    #[serde(default)]
    pub message_id: Option<MessageId>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    ringing: Vec<UserId>,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    ongoing_rings: Option<BTreeMap<UserId, Option<UserId>>>,
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub voice_states: Vec<VoiceState>,
}

impl CallUpdate {
    pub fn rings(&self) -> BTreeMap<UserId, Option<UserId>> {
        match &self.ongoing_rings {
            Some(rings) => rings.clone(),
            None => self.ringing.iter().map(|user| (*user, None)).collect(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct CallDelete {
    pub channel_id: ChannelId,
    #[serde(default, deserialize_with = "crate::lenient::option")]
    unavailable: Option<bool>,
}

impl CallDelete {
    pub fn is_outage(self) -> bool {
        self.unavailable == Some(true)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageCall {
    #[serde(default, deserialize_with = "crate::lenient::vec")]
    pub participants: Vec<UserId>,
    #[serde(default)]
    pub ended_timestamp: Option<String>,
}

#[cfg(test)]
mod tests;
