use super::*;

impl Cache {
    fn slow_mode(&self, channel: &Channel) -> Option<u32> {
        let seconds = channel.rate_limit_per_user.filter(|seconds| *seconds > 0)?;
        let exempt = self
            .permissions(channel)
            .contains(Permissions::BYPASS_SLOWMODE);
        (!exempt).then_some(seconds)
    }

    pub(super) fn start_cooldown(&mut self, message: &Message) {
        if self.me.as_ref().is_none_or(|me| me.id != message.author.id) {
            return;
        }
        let Some(seconds) = self
            .channels
            .get(&message.channel_id)
            .and_then(|channel| self.slow_mode(channel))
        else {
            return;
        };
        let latest = self
            .cooldowns
            .get(&message.channel_id)
            .is_none_or(|(sent, _)| *sent < message.id);
        if latest {
            let until = crate::session::now_ms() + u64::from(seconds) * 1000;
            self.cooldowns
                .insert(message.channel_id, (message.id, until));
        }
    }

    pub(crate) fn hold_sending(&mut self, channel: ChannelId, wait: Duration) {
        self.version = self.version.wrapping_add(1);
        let now = crate::session::now_ms();
        let wait = u64::try_from(wait.as_millis()).unwrap_or(u64::MAX);
        self.cooldowns.insert(
            channel,
            (MessageId::from_timestamp_ms(now), now.saturating_add(wait)),
        );
    }

    pub fn can_send_at(&self, channel: &Channel) -> Option<u64> {
        self.slow_mode(channel)?;
        let (_, until) = *self.cooldowns.get(&channel.id)?;
        (until > crate::session::now_ms()).then_some(until)
    }
}

#[cfg(test)]
mod tests;
