use discidium_core::model::UserId;

use super::*;

const PACE: Duration = Duration::from_millis(600);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    Server(GuildId),
    Chat(ChannelId),
    Friend(UserId),
    Profile(UserId),
}

#[derive(Default)]
pub(super) struct Prefetch {
    next: f64,
    hover: Option<Destination>,
    chat: Option<ChannelId>,
}

impl State {
    pub fn hover_destination(&mut self, destination: Destination, inside: bool, tx: &mut Tx) {
        let focused = self.focused;
        let Some(client) = self.client_mut() else {
            return;
        };
        if !inside {
            if client.prefetch.hover == Some(destination) {
                client.prefetch.hover = None;
                client.prefetch.chat = None;
            }
            return;
        }
        if !focused || client.is_locked() {
            return;
        }
        let now = tx.clock();
        let remaining = client.prefetch.next - now;
        if remaining > 0.0 {
            tx.defer_hover_enter(Duration::from_secs_f64(remaining));
            return;
        }
        client.prefetch.hover = Some(destination);
        client.prefetch.chat = None;
        let channel = match destination {
            Destination::Server(guild) => client.entrance(guild),
            Destination::Chat(id) => Some(id),
            Destination::Friend(id) => client.session.cache().direct_channel(id),
            Destination::Profile(id) => {
                let cache = client.session.cache();
                if cache.user(id).is_none() || cache.is_blocked(id) || client.profile.is_some() {
                    return;
                }
                drop(cache);
                let guild = match client.place {
                    Place::Guild(guild) => Some(guild),
                    Place::Home => None,
                };
                if client.online() && client.session.load_profile(id, guild) {
                    client.prefetch.next = now + PACE.as_secs_f64();
                }
                self.warm_profile_images(id);
                return;
            }
        };
        let Some(channel) = channel.filter(|id| Some(*id) != client.channel) else {
            return;
        };
        let cache = client.session.cache();
        if !cache.can_preview(channel) {
            return;
        }
        let forum = cache
            .channel(channel)
            .is_some_and(|info| info.kind.has_posts());
        let loaded = cache
            .messages(channel)
            .is_some_and(|messages| messages.history_loaded || messages.needs_refresh());
        if !forum && !loaded && cache.preview_waiting(channel) {
            tx.defer_hover_enter(Duration::from_millis(120));
            return;
        }
        drop(cache);
        if forum {
            if client.online() && client.session.prefetch_forum(channel) {
                client.prefetch.next = now + PACE.as_secs_f64();
            }
        } else if loaded {
            self.warm_chat_images(channel);
        } else if client.online() {
            client.prefetch.chat = Some(channel);
            if client.session.prefetch_history(channel) {
                client.prefetch.next = now + PACE.as_secs_f64();
            }
        }
    }

    pub(super) fn prefetch_finished(&mut self, event: &ClientEvent) {
        let Some(client) = self.client() else {
            return;
        };
        if let ClientEvent::HistoryLoaded { channel } = event
            && client.prefetch.chat == Some(*channel)
            && client.channel != Some(*channel)
            && client.session.cache().can_preview(*channel)
        {
            self.warm_chat_images(*channel);
        } else if let ClientEvent::ProfileLoaded { user } = event
            && client.prefetch.hover == Some(Destination::Profile(*user))
        {
            self.warm_profile_images(*user);
        }
    }

    fn warm_profile_images(&mut self, id: UserId) {
        let Some(client) = self.client() else {
            return;
        };
        let guild = match client.place {
            Place::Guild(guild) => Some(guild),
            Place::Home => None,
        };
        let Some(profile) =
            snapshot::profile_view(&client.session.cache(), guild, id, &client.today())
        else {
            return;
        };
        for (url, size) in profile.images().take(6) {
            self.images.request(&url, size);
        }
    }
}
