use discidium_http::{ChannelPlace, MovedTo};

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChannelMove {
    pub dragged: ChannelId,
    pub onto: ChannelId,
}

const fn is_voice(channel: &Channel) -> bool {
    matches!(channel.kind, ChannelKind::Voice | ChannelKind::Stage)
}

fn is_category(channel: &Channel) -> bool {
    channel.kind == ChannelKind::Category
}

impl Cache {
    pub fn is_synced(&self, channel: &Channel) -> bool {
        let Some(parent) = channel.parent_id.and_then(|id| self.channels.get(&id)) else {
            return false;
        };
        let sorted = |channel: &Channel| {
            let mut overwrites = channel.permission_overwrites.clone();
            overwrites.retain(|overwrite| {
                overwrite.allow != Permissions::NONE || overwrite.deny != Permissions::NONE
            });
            overwrites.sort_by_key(|overwrite| overwrite.id);
            overwrites
        };
        sorted(channel) == sorted(parent)
    }

    fn bucket(
        &self,
        guild: &GuildInfo,
        like: &Channel,
        parent: Option<ChannelId>,
    ) -> Vec<&Channel> {
        let mut bucket: Vec<&Channel> = guild
            .channels
            .iter()
            .filter_map(|id| self.channels.get(id))
            .filter(|channel| {
                !channel.kind.is_thread()
                    && is_category(channel) == is_category(like)
                    && is_voice(channel) == is_voice(like)
                    && channel.parent_id == parent
            })
            .collect();
        bucket.sort_by_key(|channel| (channel.position.unwrap_or_default(), channel.id));
        bucket
    }

    pub fn arrange(&self, wanted: ChannelMove) -> Vec<ChannelPlace> {
        let ChannelMove { dragged, onto } = wanted;
        let (Some(dragged), Some(onto)) = (self.channels.get(&dragged), self.channels.get(&onto))
        else {
            return Vec::new();
        };
        let Some(guild) = dragged.guild_id.and_then(|guild| self.guilds.get(&guild)) else {
            return Vec::new();
        };
        if dragged.id == onto.id
            || onto.guild_id != dragged.guild_id
            || dragged.kind.is_thread()
            || onto.kind.is_thread()
        {
            return Vec::new();
        }
        let into_category = is_category(onto) && !is_category(dragged);
        let onto = if is_category(dragged) && !is_category(onto) {
            let Some(category) = onto.parent_id.and_then(|id| self.channels.get(&id)) else {
                return Vec::new();
            };
            category
        } else {
            onto
        };
        let parent = if is_category(dragged) {
            None
        } else if into_category {
            Some(onto.id)
        } else {
            onto.parent_id
        };
        let before = self.bucket(guild, dragged, parent);
        let from = before.iter().position(|channel| channel.id == dragged.id);
        let target = before.iter().position(|channel| channel.id == onto.id);
        let mut after: Vec<&Channel> = before
            .iter()
            .copied()
            .filter(|channel| channel.id != dragged.id)
            .collect();
        let slot = if into_category {
            0
        } else {
            target.unwrap_or(after.len()).min(after.len())
        };
        after.insert(slot, dragged);
        let moved_to = (dragged.parent_id != parent).then(|| MovedTo {
            parent,
            sync: self.is_synced(dragged),
        });
        if moved_to.is_none() && from == Some(slot) {
            return Vec::new();
        }
        after
            .into_iter()
            .zip(0..)
            .map(|(channel, position)| ChannelPlace {
                channel: channel.id,
                position,
                moved_to: moved_to.filter(|_| channel.id == dragged.id),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
