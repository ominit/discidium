use super::*;
use crate::images::{AVATAR_PT, EMOJI_PT};

const MESSAGES: usize = 12;
const IMAGES: usize = 12;

pub fn tail_images(cache: &Cache, channel: ChannelId) -> Vec<(String, f32)> {
    let (Some(channel), Some(messages)) = (cache.channel(channel), cache.messages(channel)) else {
        return Vec::new();
    };
    let guild = channel.guild_id;
    let avatar = |user: &User| {
        let user = cache.user(user.id).unwrap_or(user);
        user.avatar_url(AVATAR_SIZE)
            .filter(|_| !cache.is_blocked(user.id))
    };
    let mentioned = |id| avatar(cache.user(id)?);
    let lookup = CacheNames::new(cache, guild);
    let names = Names {
        avatar: &mentioned,
        ..lookup.names()
    };
    let shown = messages
        .entries()
        .iter()
        .rev()
        .map(|entry| system::thread_start(cache, &entry.message).unwrap_or(&entry.message))
        .filter(|message| !cache.is_blocked(message.author.id))
        .take(MESSAGES);
    let mut images = Vec::new();
    for message in shown {
        let text = system::line(cache, guild, message).map_or_else(
            || {
                let forwarded = message.message_snapshots.first();
                let content =
                    forwarded.map_or(&message.content, |original| &original.message.content);
                markdown::render_with(content, &names)
            },
            |(_, line)| line,
        );
        let replied = message
            .referenced_message
            .as_ref()
            .map(|replied| &replied.author)
            .or_else(|| message.interaction.as_ref().map(|used| &used.user));
        let latest = cache
            .thread_on(message)
            .and_then(|thread| cache.latest_reply(thread.id))
            .map(|reply| &reply.author);
        let badge = cache
            .user(message.author.id)
            .unwrap_or(&message.author)
            .server_tag()
            .and_then(|tag| tag.badge);
        let people = [Some(&message.author), replied, latest]
            .into_iter()
            .flatten()
            .filter_map(avatar)
            .chain(badge)
            .map(|url| (url, AVATAR_PT));
        let answers = message.poll.iter().flat_map(|poll| &poll.answers);
        let emoji = message
            .reactions
            .iter()
            .map(|reaction| &reaction.emoji)
            .chain(answers.filter_map(|answer| answer.poll_media.emoji.as_ref()))
            .filter_map(|emoji| {
                let url = markdown::Emoji::url_for(emoji.id?.get(), emoji.animated);
                Some((url, EMOJI_PT))
            });
        for image in people.chain(text.images()).chain(emoji) {
            if images.contains(&image) {
                continue;
            }
            images.push(image);
            if images.len() == IMAGES {
                return images;
            }
        }
    }
    images
}

#[cfg(test)]
mod tests;
