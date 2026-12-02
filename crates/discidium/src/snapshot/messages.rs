use super::*;

const QUICK_REACTIONS: [&str; 10] = ["👍", "👎", "❤️", "😂", "😮", "😢", "🎉", "🔥", "👀", "✅"];

const PICKER_CUSTOM: usize = 30;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReactionChoice {
    pub label: String,
    pub image: Option<String>,
    pub emoji: discidium_core::model::ReactionEmoji,
}

pub(super) fn reaction_choices(cache: &Cache, guild: Option<GuildId>) -> Vec<ReactionChoice> {
    let quick = QUICK_REACTIONS.iter().map(|emoji| ReactionChoice {
        label: (*emoji).to_owned(),
        image: None,
        emoji: discidium_core::model::ReactionEmoji {
            id: None,
            name: Some((*emoji).to_owned()),
            animated: false,
        },
    });
    let custom = guild
        .and_then(|guild| cache.guild(guild))
        .map(|info| info.emojis.as_slice())
        .unwrap_or_default()
        .iter()
        .filter(|emoji| emoji.available)
        .take(PICKER_CUSTOM)
        .map(|emoji| ReactionChoice {
            label: format!(":{}:", emoji.name),
            image: Some(markdown::Emoji::url_for(emoji.id.get(), emoji.animated)),
            emoji: discidium_core::model::ReactionEmoji {
                id: Some(emoji.id.cast()),
                name: Some(emoji.name.clone()),
                animated: emoji.animated,
            },
        });
    quick.chain(custom).collect()
}

pub(super) fn channel_view(
    cache: &Cache,
    channel: &Channel,
    now: Instant,
    today: &ZonedDateTime,
    unread_from: Option<MessageId>,
) -> ChannelView {
    let label = cache.channel_label(channel);
    let parent = channel
        .kind
        .is_thread()
        .then(|| channel.parent_id.and_then(|parent| cache.channel(parent)))
        .flatten();
    let (title, placeholder) = if channel.kind.is_private() {
        (label.clone(), format!("Message @{label}"))
    } else if let Some(parent) = parent {
        (
            format!("#{} › {label}", cache.channel_label(parent)),
            format!("Message {label}"),
        )
    } else {
        (format!("#{label}"), format!("Message #{label}"))
    };
    let guild = channel.guild_id;
    let lookup = CacheNames::new(cache, guild);
    let names = lookup.names();
    let me = cache.me().map(|me| me.id);
    let entries = cache
        .messages(channel.id)
        .map(|messages| messages.entries())
        .unwrap_or_default();
    let mut messages = Vec::with_capacity(entries.len());
    let mut previous: Option<(UserId, u64)> = None;
    let mut previous_day: Option<String> = None;
    let mut divider_placed = false;
    for entry in entries {
        let message = &entry.message;
        let sent_at =
            parse_timestamp_ms(&message.timestamp).unwrap_or_else(|| message.id.timestamp_ms());
        let day_label = day_label(sent_at, today);
        let day = (previous_day.as_ref() != Some(&day_label)).then(|| day_label.clone());
        previous_day = Some(day_label);
        let header = day.is_some()
            || previous.is_none_or(|(author, at)| {
                author != message.author.id || sent_at.saturating_sub(at) > GROUP_GAP_MS
            });
        previous = Some((message.author.id, sent_at));
        let delivery = match &entry.state {
            MessageState::Sent => Delivery::Sent,
            MessageState::Pending => Delivery::Pending,
            MessageState::Failed(error) => Delivery::Failed(error.clone()),
        };
        let author = guild
            .and_then(|guild| cache.nickname(guild, message.author.id))
            .map_or_else(|| author_name(cache, &message.author), str::to_owned);
        let author_color = guild.and_then(|guild| cache.role_color(guild, message.author.id));
        let own = me == Some(message.author.id);
        let new_divider = !divider_placed
            && !own
            && entry.state == MessageState::Sent
            && unread_from.is_some_and(|read| message.id > read);
        divider_placed |= new_divider;
        let mentioned = !own && cache.mentions_me(message);
        let (content, formatted) = match system_line(message.kind, &author, &message.content) {
            Some(line) => {
                let formatted = crate::markdown::Rendered {
                    styles: vec![(0, line.len(), crate::markdown::Style::Italic)],
                    text: line.clone(),
                    ..crate::markdown::Rendered::default()
                };
                (line, formatted)
            }
            None => {
                let mut raw = message.content.clone();
                for sticker in message
                    .sticker_items
                    .iter()
                    .filter(|sticker| sticker.image_url().is_none())
                {
                    if !raw.is_empty() {
                        raw.push('\n');
                    }
                    raw.push_str(&format!("[Sticker: {}]", sticker.name));
                }
                let formatted = markdown::render_with(&raw, &names);
                (formatted.text.clone(), formatted)
            }
        };
        let embeds: Vec<EmbedItem> = message.embeds.iter().filter_map(embed_item).collect();
        let reactions: Vec<ReactionItem> = message
            .reactions
            .iter()
            .map(|reaction| ReactionItem {
                label: match (&reaction.emoji.name, reaction.emoji.id) {
                    (Some(name), Some(_)) => format!(":{name}:"),
                    (Some(name), None) => name.clone(),
                    (None, _) => "?".to_owned(),
                },
                count: reaction.count,
                me: reaction.me,
                image: reaction
                    .emoji
                    .id
                    .map(|id| markdown::Emoji::url_for(id.get(), reaction.emoji.animated)),

                emoji: reaction.emoji.clone(),
            })
            .collect();
        let attachments: Vec<AttachmentItem> =
            message.attachments.iter().map(attachment_item).collect();
        let reply = message.referenced_message.as_ref().map(|replied| {
            format!(
                "{}: {}",
                author_name(cache, &replied.author),
                render_content(&replied.content, &names)
            )
        });
        let edited = message.edited_timestamp.is_some();
        let author_platforms = if header {
            platforms(cache, message.author.id)
        } else {
            Vec::new()
        };
        let mut hasher = DefaultHasher::new();
        (
            &content,
            &day,
            &formatted,
            &embeds,
            &reactions,
            &delivery,
            header,
            edited,
            &attachments,
            &reply,
            &author,
            &author_platforms,
        )
            .hash(&mut hasher);
        (author_color, mentioned, new_divider).hash(&mut hasher);
        messages.push(MessageItem {
            id: message.id,
            day,
            avatar: header
                .then(|| {
                    cache
                        .user(message.author.id)
                        .unwrap_or(&message.author)
                        .avatar_url(AVATAR_SIZE)
                })
                .flatten(),
            raw: message.content.clone(),
            own,
            author_color,
            mentioned,
            new_divider,
            key: format!("msg-{}", message.id),
            author_id: message.author.id,
            initials: initials(&author),
            author,
            time: time_label(sent_at, today),
            clock: crate::format::clock(sent_at, today),

            content,
            formatted,
            embeds,
            reactions,
            header,
            edited,
            delivery,
            attachments,
            reply_to: message
                .referenced_message
                .as_ref()
                .map(|replied| replied.id),
            reply,
            platforms: author_platforms,
            stickers: message
                .sticker_items
                .iter()
                .filter_map(|sticker| Some((sticker.name.clone(), sticker.image_url()?)))
                .collect(),
            link: format!(
                "https://discord.com/channels/{}/{}/{}",
                guild.map_or_else(|| "@me".to_owned(), |guild| guild.to_string()),
                channel.id,
                message.id
            ),
            version: hasher.finish(),
        });
    }
    let typing = typing_line(&cache.typing(channel.id, now));
    let state = cache.messages(channel.id);
    ChannelView {
        id: channel.id,
        title,
        topic: channel.topic.clone().filter(|topic| !topic.is_empty()),
        placeholder,
        can_send: cache
            .permissions(channel)
            .contains(discidium_core::model::Permissions::SEND_MESSAGES),
        reaction_choices: reaction_choices(cache, channel.guild_id),
        forum: channel.kind.has_posts().then(|| Forum {
            loaded: cache.forum_loaded(channel.id),
            posts: post_items(cache, channel, today),
        }),
        messages,
        history_loaded: state.is_some_and(|state| state.history_loaded),
        reached_start: state.is_some_and(|state| state.reached_start),
        detached: state.is_some_and(|state| state.detached),
        threadable: channel.guild_id.is_some()
            && !channel.kind.is_thread()
            && channel.kind.has_text()
            && cache.me().is_some_and(|me| !me.bot),
        joinable: channel.kind.is_thread()
            && !channel.is_archived()
            && !cache.is_joined(channel.id)
            && cache.me().is_some_and(|me| !me.bot),

        typing,
    }
}

fn system_line(kind: u8, author: &str, content: &str) -> Option<String> {
    Some(match kind {
        1 => format!("{author} added someone to the group."),
        2 => format!("{author} removed someone from the group."),
        3 => format!("{author} started a call."),
        4 => format!("{author} changed the channel name: {content}"),
        5 => format!("{author} changed the channel icon."),
        6 => format!("{author} pinned a message to this channel."),
        7 => format!("{author} joined the server."),
        8 => format!("{author} boosted the server."),
        9..=11 => format!("{author} boosted the server, and it reached a new level."),
        12 => format!("{author} followed this channel."),
        18 => format!("{author} started a thread: {content}"),
        _ => return None,
    })
}

pub(super) fn author_name(cache: &Cache, author: &User) -> String {
    cache
        .user(author.id)
        .unwrap_or(author)
        .display_name()
        .to_owned()
}

fn typing_line(users: &[&User]) -> Option<String> {
    match users {
        [] => None,
        [one] => Some(format!("{} is typing...", one.display_name())),
        [one, two] => Some(format!(
            "{} and {} are typing...",
            one.display_name(),
            two.display_name()
        )),
        [_, _, _, ..] => Some("Several people are typing...".to_owned()),
    }
}
