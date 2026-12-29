use super::*;

impl State {
    pub(super) fn warm_chat_images(&mut self, channel: ChannelId) {
        let Some(client) = self.client() else {
            return;
        };
        let wanted = snapshot::tail_images(&client.session.cache(), channel);
        for (url, size_pt) in wanted {
            self.images.request(&url, size_pt);
        }
    }
}
