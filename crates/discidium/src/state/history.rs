use std::collections::VecDeque;

use discidium_core::model::{ChannelKind, Permissions};

use super::*;
use crate::snapshot::FriendsTab;

const LIMIT: usize = 100;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Location {
    Friends(FriendsTab),
    Guild(GuildId),
    Channel(Place, ChannelId),
}

pub(super) fn can_visit(cache: &Cache, id: ChannelId) -> bool {
    Location::channel(cache, id).is_ok()
}

impl Location {
    fn channel(cache: &Cache, id: ChannelId) -> Result<Self, &'static str> {
        let missing = "That channel was deleted, or you don't have access to it.";
        let channel = cache.channel(id).ok_or(missing)?;
        if channel.kind.is_private() {
            return Ok(Self::Channel(Place::Home, id));
        }
        let guild = channel.guild_id.ok_or(missing)?;
        if cache.guild(guild).is_none_or(|guild| guild.unavailable)
            || (channel.kind.is_thread()
                && channel.parent_id.and_then(|id| cache.channel(id)).is_none())
        {
            return Err(missing);
        }
        if !cache.can_view(channel)
            || (channel.kind == ChannelKind::PrivateThread
                && !cache.is_joined(id)
                && !cache
                    .allowed_in(channel)
                    .contains(Permissions::MANAGE_THREADS))
        {
            return Err("You don't have access to that channel.");
        }
        if !channel.kind.has_text() && !channel.kind.has_posts() {
            return Err("That kind of channel can't be opened.");
        }
        Ok(Self::Channel(Place::Guild(guild), id))
    }

    fn available(self, cache: &Cache) -> bool {
        match self {
            Self::Friends(_) => true,
            Self::Guild(id) => cache.guild(id).is_some_and(|guild| !guild.unavailable),
            Self::Channel(_, id) => Self::channel(cache, id) == Ok(self),
        }
    }
}

#[derive(Default)]
pub(super) struct History {
    back: VecDeque<Location>,
    forward: VecDeque<Location>,
}

impl History {
    pub(super) fn forget_dm(&mut self, id: ChannelId) {
        let dm = Location::Channel(Place::Home, id);
        self.back.retain(|entry| *entry != dm);
        self.forward.retain(|entry| *entry != dm);
    }
}

impl ClientScreen {
    fn location(&self) -> Location {
        match (self.place, self.channel) {
            (place, Some(id)) => Location::Channel(place, id),
            (Place::Home, None) => Location::Friends(self.friends_tab),
            (Place::Guild(id), None) => Location::Guild(id),
        }
    }

    pub(super) fn visit(&mut self, channel: ChannelId) -> Result<(), &'static str> {
        let next = Location::channel(&self.session.cache(), channel)?;
        self.navigate(next);
        Ok(())
    }

    pub(super) fn entrance(&self, guild: GuildId) -> Option<ChannelId> {
        let cache = self.session.cache();
        self.last_channels
            .get(&guild)
            .copied()
            .filter(|&id| Location::Channel(Place::Guild(guild), id).available(&cache))
            .or_else(|| snapshot::first_channel(&cache, guild, unix_ms()))
    }

    pub(super) fn visit_guild(&mut self, guild: GuildId) {
        if let Some(channel) = self.entrance(guild) {
            self.navigate(Location::Channel(Place::Guild(guild), channel));
        } else {
            self.navigate(Location::Guild(guild));
        }
    }

    pub(super) fn visit_friends(&mut self, tab: FriendsTab) {
        self.navigate(Location::Friends(tab));
    }

    fn navigate(&mut self, next: Location) {
        let here = self.location();
        if here != next {
            self.history.back.push_back(here);
            if self.history.back.len() > LIMIT {
                self.history.back.pop_front();
            }
            self.history.forward.clear();
        }
        self.display(next);
    }

    fn display(&mut self, next: Location) {
        if !matches!(next, Location::Channel(Place::Guild(_), _)) {
            self.session.stop_watching_thread();
        }
        match next {
            Location::Channel(place, id) => {
                self.place = place;
                self.open(id);
                return;
            }
            Location::Friends(tab) => {
                self.friends_tab = tab;
                self.place = Place::Home;
            }
            Location::Guild(guild) => self.place = Place::Guild(guild),
        }
        self.leave_channel();
        self.settings = None;
        self.hide_profile();
        self.refresh();
    }

    fn destination(&self, stack: &VecDeque<Location>) -> Option<(usize, Location)> {
        if stack.is_empty() || self.settings.is_some() {
            return None;
        }
        let cache = self.session.cache();
        if cache.required_action().is_some() {
            return None;
        }
        let here = self.location();
        let found = stack
            .iter()
            .copied()
            .enumerate()
            .rev()
            .find(|&(_, entry)| entry != here && entry.available(&cache));
        drop(cache);
        found
    }

    pub(crate) fn can_go_back(&self) -> bool {
        self.destination(&self.history.back).is_some()
    }

    pub(crate) fn can_go_forward(&self) -> bool {
        self.destination(&self.history.forward).is_some()
    }
}

impl State {
    pub(crate) fn go_back(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        if let Some((index, next)) = client.destination(&client.history.back) {
            client.history.forward.push_back(client.location());
            client.history.back.truncate(index);
            client.display(next);
        }
    }

    pub(crate) fn go_forward(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        if let Some((index, next)) = client.destination(&client.history.forward) {
            client.history.back.push_back(client.location());
            client.history.forward.truncate(index);
            client.display(next);
        }
    }
}
