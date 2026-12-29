use super::*;

const CREATE: u8 = 18;
const SET_PAUSED: u8 = 22;

impl Stream {
    pub(in crate::session) fn outgoing(&self) -> Option<&Voice> {
        if self.stage != StreamStage::Live || self.paused {
            return None;
        }
        Some(&self.link.as_ref()?.voice)
    }
}

impl Shared {
    pub(in crate::session) fn end_broadcast(&self, stream: Option<Stream>) {
        if let Some(stream) = stream
            && !stream.stage.is_over()
        {
            self.send_raw(STOP, json!({ "stream_key": stream.key }));
        }
    }
}

impl Session {
    pub fn broadcast(&self) -> Option<StreamState> {
        self.shared
            .with_call(|call| call.as_ref()?.broadcast.as_ref().map(Stream::state))
    }

    pub fn set_broadcast(&self, enabled: bool) -> bool {
        if !enabled {
            if let Some(stream) = self
                .shared
                .with_call(|call| call.as_mut()?.broadcast.take())
            {
                self.shared.end_broadcast(Some(stream));
                self.shared.publish(&ClientEvent::CallChanged);
            }
            return true;
        }
        let Some(request) = self.shared.with_publisher(|call, key| {
            if call
                .broadcast
                .as_ref()
                .is_some_and(|stream| !stream.stage.is_over())
            {
                return None;
            }
            let stream = Stream::new(&self.shared, key, None);
            let turn = stream.turn;
            call.broadcast = Some(stream);
            Some((key, turn))
        }) else {
            return false;
        };
        let Some((key, turn)) = request else {
            return true;
        };
        let data = json!({
            "type": if key.guild.is_some() { "guild" } else { "call" },
            "guild_id": key.guild,
            "channel_id": key.channel,
            "preferred_region": null,
        });
        if !self.shared.send_raw(CREATE, data) {
            self.shared.with_call(|call| {
                call.as_mut()?
                    .broadcast
                    .take_if(|stream| stream.turn == turn)
            });
            self.shared.publish(&ClientEvent::CallChanged);
            return false;
        }
        self.shared
            .send_raw(SET_PAUSED, json!({ "stream_key": key, "paused": false }));
        check_answer(&self.shared, key, turn);
        self.shared.publish(&ClientEvent::CallChanged);
        true
    }
}
