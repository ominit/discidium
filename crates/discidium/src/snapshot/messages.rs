use discidium_core::model::{Attachment, Message, SnapshotMessage, StickerItem};

use super::*;

const QUICK_REACTIONS: [&str; 10] = ["👍", "👎", "❤️", "😂", "😮", "😢", "🎉", "🔥", "👀", "✅"];

const PICKER_CUSTOM: usize = 30;

const REPLY: u8 = 19;

const REACTORS_SHOWN: usize = 5;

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

struct Shown<'a> {
    content: &'a str,
    attachments: &'a [Attachment],
    embeds: &'a [serde_json::Value],
    stickers: &'a [StickerItem],
    components: &'a [serde_json::Value],
}

impl<'a> Shown<'a> {
    fn new(message: &'a Message, forwarded: Option<&'a SnapshotMessage>) -> Self {
        match forwarded {
            Some(original) => Self {
                content: &original.content,
                attachments: &original.attachments,
                embeds: &original.embeds,
                stickers: &original.sticker_items,
                components: &original.components,
            },
            None => Self {
                content: &message.content,
                attachments: &message.attachments,
                embeds: &message.embeds,
                stickers: &message.sticker_items,
                components: &message.components,
            },
        }
    }
}

pub(super) fn channel_view(
    cache: &Cache,
    channel: &Channel,
    now: Instant,
    today: &ZonedDateTime,
    unread_from: Option<MessageId>,
    show_blocked: bool,
) -> ChannelView {
    let label = cache.channel_label(channel);
    let parent = channel
        .kind
        .is_thread()
        .then(|| channel.parent_id.and_then(|parent| cache.channel(parent)))
        .flatten();
    let placeholder = if channel.kind.is_private() {
        format!("Message @{label}")
    } else if parent.is_some() || channel_look(channel) == ChannelLook::Voice {
        format!("Message {label}")
    } else {
        format!("Message #{label}")
    };
    let guild = channel.guild_id;
    let lookup = CacheNames::new(cache, guild);
    let names = lookup.names();
    let me = cache.me().map(|me| me.id);
    let entries = cache
        .messages(channel.id)
        .map(|messages| messages.entries())
        .unwrap_or_default();
    let mut messages: Vec<MessageItem> = Vec::with_capacity(entries.len());
    let mut previous: Option<(UserId, u64)> = None;
    let mut previous_day: Option<String> = None;
    let mut divider_placed = false;
    let now_ms = u64::try_from(today.timestamp().as_millisecond()).unwrap_or_default();
    for entry in entries {
        let message = &entry.message;
        let blocked = !show_blocked && cache.is_blocked(message.author.id);
        if blocked && let Some(run) = messages.last_mut().filter(|last| last.blocked > 0) {
            run.blocked += 1;
            run.version = run.version.wrapping_add(1);
            previous = None;
            continue;
        }
        let forwarded = message
            .message_snapshots
            .first()
            .map(|snapshot| &snapshot.message);
        let shown = Shown::new(message, forwarded);
        let sent_at =
            parse_timestamp_ms(&message.timestamp).unwrap_or_else(|| message.id.timestamp_ms());
        let day_label = day_label(sent_at, today);
        let day = (previous_day.as_ref() != Some(&day_label)).then(|| day_label.clone());
        previous_day = Some(day_label);
        let header = day.is_some()
            || message.referenced_message.is_some()
            || message.interaction.is_some()
            || is_system(message.kind)
            || previous.is_none_or(|(author, at)| {
                author != message.author.id || sent_at.saturating_sub(at) > GROUP_GAP_MS
            });
        previous = (!blocked && !is_system(message.kind)).then_some((message.author.id, sent_at));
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
        let system = system_line(message.kind, &author, message, cache);
        let system_kind = system.as_ref().map(|(kind, _)| *kind);
        let mut embeds: Vec<EmbedItem> = shown.embeds.iter().filter_map(embed_item).collect();
        let only_media = embeds
            .iter()
            .any(|embed| embed.media_only && embed.url.as_deref() == Some(shown.content.trim()));
        let (content, formatted) = match system {
            Some((_, line)) => {
                let formatted = crate::markdown::Rendered {
                    styles: vec![(0, author.len(), crate::markdown::Style::Bold)],
                    text: line.clone(),
                    ..crate::markdown::Rendered::default()
                };
                (line, formatted)
            }
            None => {
                let mut raw = if only_media {
                    String::new()
                } else {
                    shown.content.to_owned()
                };
                for sticker in shown
                    .stickers
                    .iter()
                    .filter(|sticker| sticker.image_url().is_none())
                {
                    if !raw.is_empty() {
                        raw.push('\n');
                    }
                    raw.push_str(&format!("[Sticker: {}]", sticker.name));
                }
                let formatted = markdown::render_with(&raw, &names);
                let content = if only_media {
                    shown.content.to_owned()
                } else {
                    formatted.text.clone()
                };
                (content, formatted)
            }
        };
        for embed in &mut embeds {
            embed.gif.take_if(|_| cache.me().is_none_or(|me| me.bot));
            embed.favorite = embed.gif.as_ref().is_some_and(|gif| {
                cache
                    .favorite_gifs()
                    .is_some_and(|favorites| favorites.contains(&gif.url))
            });
        }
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

                reactors: reactors(cache, channel, message.id, &reaction.emoji),
                emoji: reaction.emoji.clone(),
            })
            .collect();
        let attachments: Vec<AttachmentItem> =
            shown.attachments.iter().map(attachment_item).collect();
        let reply = message
            .referenced_message
            .as_ref()
            .map(|replied| {
                let text = render_content(&replied.content, &names).replace('\n', " ");
                reply_item(
                    cache,
                    guild,
                    &replied.author,
                    if text.is_empty() {
                        "Click to see the attachment".to_owned()
                    } else {
                        text
                    },
                )
            })
            .or_else(|| {
                let used = message.interaction.as_ref()?;
                (!used.name.is_empty())
                    .then(|| reply_item(cache, guild, &used.user, format!("used /{}", used.name)))
            })
            .or_else(|| {
                (message.kind == REPLY).then(|| ReplyItem {
                    author: None,
                    color: None,
                    initials: String::new(),
                    seed: 0,
                    avatar: None,
                    text: "The original message was deleted".to_owned(),
                })
            });
        let mut components = component_items(shown.components, &names);
        if forwarded.is_some() {
            deactivate(&mut components);
        }
        let poll = message.poll.as_ref().map(|poll| poll_item(poll, now_ms));
        let edited = message.edited_timestamp.is_some();
        let author_platforms = if header {
            platforms(cache, message.author.id)
        } else {
            Vec::new()
        };
        let author_tag = header
            .then(|| {
                cache
                    .user(message.author.id)
                    .unwrap_or(&message.author)
                    .server_tag()
            })
            .flatten();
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
        author_tag.hash(&mut hasher);
        (author_color, mentioned, new_divider, system_kind).hash(&mut hasher);
        (
            &components,
            &poll,
            forwarded.is_some(),
            message.pinned,
            blocked,
        )
            .hash(&mut hasher);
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
            raw: shown.content.to_owned(),
            own,
            bot: message.author.bot,
            author_tag,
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
            system: system_kind,
            forwarded: forwarded.is_some(),
            private: message.is_ephemeral(),
            blocked: u32::from(blocked),
            pinned: message.pinned,
            poll,
            components,
            platforms: author_platforms,
            stickers: shown
                .stickers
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
        title: label,
        look: channel_look(channel),
        private: is_private(channel),
        parent: parent.map(|parent| (parent.id, cache.channel_label(parent))),
        person: match (channel.kind, cache.recipients(channel).as_slice()) {
            (ChannelKind::Dm, [only]) => Some(ChannelPerson {
                id: only.id,
                username: only.username.clone(),
                initials: initials(only.display_name()),
                avatar: only.avatar_url(AVATAR_SIZE),
                status: cache
                    .presence(only.id)
                    .map_or(Status::Offline, |presence| presence.status),
            }),
            _ => None,
        },
        topic: channel.topic.clone().filter(|topic| !topic.is_empty()),
        placeholder,
        can_send: cache
            .permissions(channel)
            .contains(Permissions::SEND_MESSAGES),
        can_attach: channel.kind.is_private()
            || cache
                .permissions(channel)
                .contains(Permissions::ATTACH_FILES),
        reaction_choices: reaction_choices(cache, channel.guild_id),
        forum: channel.kind.has_posts().then(|| Forum {
            loaded: cache.forum_loaded(channel.id),
            posts: post_items(cache, channel, today),
        }),
        messages,
        history_loaded: state.is_some_and(|state| state.history_loaded),
        reached_start: state.is_some_and(|state| state.reached_start),
        detached: state.is_some_and(|state| state.detached),
        can_moderate: channel.guild_id.is_some()
            && cache
                .permissions(channel)
                .contains(Permissions::MANAGE_MESSAGES),
        slowmode: slowmode(cache, channel),
        can_pin: channel.kind.is_private()
            || cache
                .permissions(channel)
                .contains(Permissions::PIN_MESSAGES),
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

fn reactors(
    cache: &Cache,
    channel: &Channel,
    message: MessageId,
    emoji: &discidium_core::model::ReactionEmoji,
) -> Vec<Reactor> {
    cache
        .reactors(channel.id, message, emoji)
        .unwrap_or_default()
        .into_iter()
        .take(REACTORS_SHOWN)
        .map(|user| {
            let name = channel
                .guild_id
                .and_then(|guild| cache.nickname(guild, user.id))
                .map_or_else(|| user.display_name().to_owned(), str::to_owned);
            Reactor {
                id: user.id,
                initials: initials(&name),
                name,
                avatar: user.avatar_url(AVATAR_SIZE),
            }
        })
        .collect()
}

fn slowmode(cache: &Cache, channel: &Channel) -> Option<String> {
    let seconds = channel.rate_limit_per_user.filter(|seconds| *seconds > 0)?;
    if cache
        .permissions(channel)
        .contains(Permissions::BYPASS_SLOWMODE)
    {
        return None;
    }
    let (amount, unit) = match seconds {
        0..60 => (seconds, "second"),
        60..3600 => (seconds / 60, "minute"),
        _ => (seconds / 3600, "hour"),
    };
    Some(if amount == 1 {
        format!("Slow mode: one message every {unit}")
    } else {
        format!("Slow mode: one message every {amount} {unit}s")
    })
}

const fn is_system(kind: u8) -> bool {
    matches!(kind, 1..=12 | 18)
}

fn system_line(
    kind: u8,
    author: &str,
    message: &Message,
    cache: &Cache,
) -> Option<(SystemKind, String)> {
    let content = message.content.as_str();
    let other = message
        .mentions
        .first()
        .map_or_else(|| "someone".to_owned(), |user| author_name(cache, user));
    let left = message
        .mentions
        .first()
        .is_none_or(|user| user.id == message.author.id);
    Some(match kind {
        1 => (
            SystemKind::Arrive,
            format!("{author} added {other} to the group."),
        ),
        2 if left => (SystemKind::Leave, format!("{author} left the group.")),
        2 => (
            SystemKind::Leave,
            format!("{author} removed {other} from the group."),
        ),
        3 => (SystemKind::Call, format!("{author} started a call.")),
        4 => (
            SystemKind::Edit,
            format!("{author} changed the channel name: {content}"),
        ),
        5 => (
            SystemKind::Edit,
            format!("{author} changed the channel icon."),
        ),
        6 => (
            SystemKind::Pin,
            format!("{author} pinned a message to this channel."),
        ),
        7 => (SystemKind::Arrive, format!("{author} joined the server.")),
        8 => (SystemKind::Boost, format!("{author} boosted the server.")),
        9..=11 => (
            SystemKind::Boost,
            format!("{author} boosted the server, and it reached a new level."),
        ),
        12 => (
            SystemKind::Follow,
            format!("{author} added {content} to this channel. Its updates will show up here."),
        ),
        18 => (
            SystemKind::Thread,
            format!("{author} started a thread: {content}"),
        ),
        _ => return None,
    })
}

fn reply_item(cache: &Cache, guild: Option<GuildId>, user: &User, text: String) -> ReplyItem {
    let name = guild
        .and_then(|guild| cache.nickname(guild, user.id))
        .map_or_else(|| author_name(cache, user), str::to_owned);
    ReplyItem {
        color: guild.and_then(|guild| cache.role_color(guild, user.id)),
        initials: initials(&name),
        seed: user.id.get(),
        avatar: cache.user(user.id).unwrap_or(user).avatar_url(AVATAR_SIZE),
        author: Some(name),
        text,
    }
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
