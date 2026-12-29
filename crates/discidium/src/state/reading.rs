use super::*;
use crate::snapshot::ChannelView;

impl ChannelView {
    pub(super) fn unread_target(&self) -> Option<&str> {
        self.messages
            .iter()
            .take(self.messages.len().saturating_sub(UNREAD_JUMP_AFTER))
            .find(|message| message.new_divider)
            .map(|message| message.key.as_str())
    }
}

impl ClientScreen {
    pub(super) fn return_to_present(&mut self, channel: ChannelId) {
        self.reading.remove(&channel);
        self.highlight = None;
        self.jump = Some(Jump::Newest);
        self.session.jump_to_present(channel);
    }

    pub(super) fn pick_reading_place(&mut self, channel: ChannelId) {
        self.unread_from = self.session.cache().unread_since(channel);
        self.caught_up = false;
        self.at_bottom = !self.reading.contains_key(&channel);
        self.jump = self
            .unread_from
            .filter(|_| self.at_bottom)
            .map(|_| Jump::Unread);
    }
}

impl State {
    pub fn remember_reading_place(
        &mut self,
        channel: ChannelId,
        pos: rune::ScrollPos,
        tx: &mut Tx,
    ) {
        tx.live_only();
        let Some(client) = self
            .client_mut()
            .filter(|client| client.channel == Some(channel))
        else {
            return;
        };
        if pos.max[1] - pos.offset[1] <= 1.0 {
            client.reading.remove(&channel);
            return;
        }
        tx.read_anchors(ChannelView::ROWS, 4, move |s: &mut State, anchors, tx| {
            tx.live_only();
            if !anchors.is_empty()
                && let Some(client) = s
                    .client_mut()
                    .filter(|client| client.channel == Some(channel))
            {
                client.reading.insert(channel, anchors);
            }
        });
    }

    pub fn restore_reading_place(&mut self, channel: ChannelId, tx: &mut Tx) {
        tx.live_only();
        let Some(client) = self
            .client_mut()
            .filter(|client| client.channel == Some(channel))
        else {
            return;
        };
        let Some(anchors) = client.reading.remove(&channel) else {
            return;
        };
        let Some(view) = client.snapshot.channel.as_ref() else {
            return;
        };
        let mut header = None;
        for anchor in anchors {
            if anchor.key == ChannelView::TOP_ROW {
                header = Some(anchor);
            } else if view
                .messages
                .iter()
                .any(|message| message.key == anchor.key)
            {
                tx.scroll_to_anchor(anchor);
                return;
            }
        }
        if let Some(key) = view.unread_target() {
            tx.scroll_center_in_instant(view.list_key(), key.to_owned());
        } else if let Some(anchor) = header {
            tx.scroll_to_anchor(anchor);
        }
    }
}
