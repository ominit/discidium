use discidium_core::model::{Attachment, Message, SnapshotMessage, StickerItem, UsedIn};

use super::*;
use crate::emoji::keys;

const QUICK_REACTIONS: [&str; 4] = ["👍", "👎", "❤️", "😂"];

const REPLY: u8 = 19;

const REACTORS_SHOWN: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReactionChoice {
    pub label: String,
    pub image: Option<String>,
    pub emoji: discidium_core::model::ReactionEmoji,
}

pub(super) fn reaction_choices(
    cache: &Cache,
    guild: Option<GuildId>,
    now_ms: u64,
) -> Vec<ReactionChoice> {
    let usual = QUICK_REACTIONS
        .iter()
        .filter_map(|emoji| emojis::get(emoji))
        .map(crate::emoji::standard);
    let mut choices: Vec<ReactionChoice> = Vec::with_capacity(QUICK_REACTIONS.len());
    for choice in keys::frequent(cache, guild, UsedIn::Reaction, now_ms)
        .filter(|choice| !choice.locked)
        .chain(usual)
    {
        if choices.iter().any(|known| known.emoji.same(&choice.emoji)) {
            continue;
        }
        choices.push(ReactionChoice {
            label: match choice.image {
                Some(_) => format!(":{}:", choice.name),
                None => choice.tag,
            },
            image: choice.image,
            emoji: choice.emoji,
        });
        if choices.len() == QUICK_REACTIONS.len() {
            break;
        }
    }
    choices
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
    today: &Today,
    unread_from: Option<MessageId>,
    show_blocked: bool,
    rows: Option<Vec<MessageItem>>,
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
    let now_ms = today.now_ms();
    let (messages, relative_times, has_reply_age) = match rows {
        Some(rows) => (rows, Vec::new(), false),
        None => format_rows(cache, channel, today, unread_from, show_blocked),
    };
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
                bot: only.bot,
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
        can_send: cache.can_send(channel),
        can_poll: channel.kind.is_private()
            || cache.permissions(channel).contains(Permissions::SEND_POLLS),
        can_record: channel.kind.is_private()
            || cache
                .permissions(channel)
                .contains(Permissions::SEND_VOICE_MESSAGES),
        can_attach: channel.kind.is_private()
            || cache
                .permissions(channel)
                .contains(Permissions::ATTACH_FILES),
        reaction_choices: reaction_choices(cache, channel.guild_id, now_ms),
        forum: channel.kind.has_posts().then(|| Forum {
            can_post: cache.can_send(channel),
            posts: PanelList::new(
                post_items(cache, channel, today),
                cache.forum_loaded(channel.id),
                cache.forum_failed(channel.id),
            ),
        }),
        messages,
        relative_times,
        has_reply_age,
        history_loaded: state.is_some_and(|state| state.history_loaded),
        reached_start: state.is_some_and(|state| state.reached_start),
        detached: state.is_some_and(|state| state.detached),
        can_moderate: channel.guild_id.is_some()
            && cache
                .permissions(channel)
                .contains(Permissions::MANAGE_MESSAGES),
        slowmode: slowmode(cache, channel),
        silenced: silenced(cache, channel, today),
        can_pin: channel.kind.is_private()
            || cache
                .permissions(channel)
                .contains(Permissions::PIN_MESSAGES),
        threadable: cache.can_start_thread(channel),
        joinable: channel.kind.is_thread()
            && !channel.is_archived()
            && !cache.is_joined(channel.id)
            && cache.me().is_some_and(|me| !me.bot),
        callable: cache.can_call(channel),
        call: calls::call_view(cache, channel),

        typing,
    }
}

fn format_rows(
    cache: &Cache,
    channel: &Channel,
    today: &Today,
    unread_from: Option<MessageId>,
    show_blocked: bool,
) -> (Vec<MessageItem>, Vec<i64>, bool) {
    let guild = channel.guild_id;
    let lookup = CacheNames::new(cache, guild).with_times(today);
    let names = lookup.names();
    let me = cache.me().map(|me| me.id);
    let entries = cache
        .messages(channel.id)
        .map(|messages| messages.entries().iter())
        .unwrap_or_default();
    let mut messages: Vec<MessageItem> = Vec::with_capacity(entries.len());
    let mut relative_times = Vec::new();
    let mut has_reply_age = false;
    let mut previous: Option<(UserId, u64)> = None;
    let mut previous_day: Option<String> = None;
    let mut divider_placed = false;
    let now_ms = today.now_ms();
    for entry in entries {
        let original = system::thread_start(cache, &entry.message);
        let starter = original.is_some();
        let message = original.unwrap_or(&entry.message);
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
        let day_label = today.day(sent_at);
        let day = (previous_day.as_ref() != Some(&day_label)).then(|| day_label.clone());
        previous_day = Some(day_label);
        let thread = cache
            .thread_on(message)
            .filter(|_| !starter)
            .map(|thread| ThreadItem {
                id: thread.id,
                name: thread.name.clone().unwrap_or_default(),
                replies: thread.message_count.unwrap_or_default(),
                latest: cache
                    .latest_reply(thread.id)
                    .map(|reply| latest_reply(cache, guild, reply, &names, now_ms)),
            });
        let header = day.is_some()
            || thread.is_some()
            || message.referenced_message.is_some()
            || message.interaction.is_some()
            || system::is_system(message.kind)
            || previous.is_none_or(|(author, at)| {
                author != message.author.id || sent_at.saturating_sub(at) > GROUP_GAP_MS
            });
        previous = (!blocked && thread.is_none() && !system::is_system(message.kind))
            .then_some((message.author.id, sent_at));
        let delivery = match &entry.state {
            MessageState::Sent => Delivery::Sent,
            MessageState::Pending => Delivery::Pending,
            MessageState::Failed(error) => Delivery::Failed(error.clone()),
        };
        let author = person_name(cache, guild, &message.author);
        let author_color = guild.and_then(|guild| cache.role_color(guild, message.author.id));
        let own = !starter && me == Some(message.author.id);
        let new_divider = !divider_placed
            && !own
            && entry.state == MessageState::Sent
            && unread_from.is_some_and(|read| entry.message.id > read);
        divider_placed |= new_divider;
        let mentioned = !own && cache.mentions_me(message);
        let system = system::line(cache, guild, message);
        let system_kind = system.as_ref().map(|(kind, _)| *kind);
        let mut embeds: Vec<EmbedItem> = shown
            .embeds
            .iter()
            .filter_map(|embed| embed_item(embed, &names))
            .collect();
        let only_media = embeds
            .iter()
            .any(|embed| embed.media_only && embed.url.as_deref() == Some(shown.content.trim()));
        let media_link =
            (only_media && system.is_none()).then(|| markdown::render_with(shown.content, &names));
        let (content, formatted) = match system {
            Some((_, line)) => (line.text.clone(), line),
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
            .filter(|_| !starter)
            .map(|reaction| ReactionItem {
                label: match (&reaction.emoji.name, reaction.emoji.id) {
                    (Some(name), Some(_)) => format!(":{name}:"),
                    (Some(name), None) => name.clone(),
                    (None, _) => "?".to_owned(),
                },
                count: reaction.count,
                supers: reaction.count_details.burst,
                me: reaction.me,
                image: reaction
                    .emoji
                    .id
                    .map(|id| markdown::Emoji::url_for(id.get(), reaction.emoji.animated)),

                reactors: reactors(cache, channel, message.id, &reaction.emoji),
                emoji: reaction.emoji.clone(),
            })
            .collect();
        let attachments: Vec<AttachmentItem> = shown
            .attachments
            .iter()
            .map(|attachment| attachment_item(attachment, message.is_voice()))
            .collect();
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
        let edited = message
            .edited_timestamp
            .as_deref()
            .map(|at| parse_timestamp_ms(at).map_or_else(String::new, |at| today.moment(at).full));
        let author_platforms = platforms(cache, message.author.id);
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
            &edited,
            &attachments,
            &reply,
            &author,
            &author_platforms,
        )
            .hash(&mut hasher);
        let call = calls::action(cache, channel, message);
        let time = today.moment(sent_at);
        time.hash(&mut hasher);
        author_tag.hash(&mut hasher);
        media_link.hash(&mut hasher);
        call.hash(&mut hasher);
        (author_color, mentioned, new_divider, system_kind).hash(&mut hasher);
        (
            &components,
            &poll,
            &thread,
            forwarded.is_some(),
            message.pinned,
            blocked,
        )
            .hash(&mut hasher);
        let item = MessageItem {
            id: entry.message.id,
            starter,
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
            key: format!("msg-{}", entry.message.id),
            author_id: message.author.id,
            initials: initials(&author),
            author,
            time,
            content,
            formatted,
            media_link,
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
            call,
            forwarded: forwarded.is_some(),
            private: message.is_ephemeral(),
            blocked: u32::from(blocked),
            pinned: message.pinned,
            poll,
            thread,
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
        };
        relative_times.extend(item.counts_from());
        has_reply_age |= item
            .thread
            .as_ref()
            .is_some_and(|thread| thread.latest.is_some());
        messages.push(item);
    }
    (messages, relative_times, has_reply_age)
}

fn reactors(
    cache: &Cache,
    channel: &Channel,
    message: MessageId,
    emoji: &discidium_core::model::ReactionEmoji,
) -> Vec<Face> {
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
            Face {
                id: user.id,
                initials: initials(&name),
                name,
                avatar: user.avatar_url(AVATAR_SIZE),
            }
        })
        .collect()
}

fn silenced(cache: &Cache, channel: &Channel, today: &Today) -> Option<String> {
    let me = cache.me()?.id;
    let until = cache.timed_out_until(channel.guild_id?, me)?;
    let muted = cache.allowed_in(channel) != Permissions::ALL;
    muted.then(|| {
        format!(
            "You're timed out in this server until {}. You can read, but not send messages, react or talk.",
            today.label(until)
        )
    })
}

fn slowmode(cache: &Cache, channel: &Channel) -> Option<String> {
    let seconds = channel.rate_limit_per_user.filter(|seconds| *seconds > 0)?;
    if cache
        .permissions(channel)
        .contains(Permissions::BYPASS_SLOWMODE)
    {
        return None;
    }
    if let Some(until) = cache.can_send_at(channel) {
        let left = until.saturating_sub(crate::state::unix_ms()).div_ceil(1000);
        return Some(format!(
            "Slow mode: you can send again in {}",
            crate::format::countdown(left)
        ));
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

fn reply_item(cache: &Cache, guild: Option<GuildId>, user: &User, text: String) -> ReplyItem {
    let name = person_name(cache, guild, user);
    ReplyItem {
        color: guild.and_then(|guild| cache.role_color(guild, user.id)),
        initials: initials(&name),
        seed: user.id.get(),
        avatar: cache.user(user.id).unwrap_or(user).avatar_url(AVATAR_SIZE),
        author: Some(name),
        text,
    }
}

fn latest_reply(
    cache: &Cache,
    guild: Option<GuildId>,
    reply: &Message,
    names: &Names<'_>,
    now_ms: u64,
) -> LatestReply {
    let author = person_name(cache, guild, &reply.author);
    let media = !reply.attachments.is_empty();
    let content = system::line(cache, guild, reply)
        .map_or_else(
            || render_content(&reply.content, names),
            |(_, line)| {
                let text = line.text.strip_prefix(&author).unwrap_or(&line.text);
                text.trim_start().to_owned()
            },
        )
        .replace('\n', " ");
    let text = if !content.is_empty() {
        content
    } else if media {
        "Sent a file".to_owned()
    } else if reply.sticker_items.is_empty() {
        "Sent a message".to_owned()
    } else {
        "Sent a sticker".to_owned()
    };
    let sent_at = parse_timestamp_ms(&reply.timestamp).unwrap_or_else(|| reply.id.timestamp_ms());
    LatestReply {
        color: guild.and_then(|guild| cache.role_color(guild, reply.author.id)),
        bot: reply.author.bot,
        initials: initials(&author),
        seed: reply.author.id.get(),
        avatar: cache
            .user(reply.author.id)
            .unwrap_or(&reply.author)
            .avatar_url(AVATAR_SIZE),
        author,
        text,
        media,
        when: crate::format::ago(sent_at, now_ms),
    }
}

pub(super) fn person_name(cache: &Cache, guild: Option<GuildId>, user: &User) -> String {
    guild
        .and_then(|guild| cache.nickname(guild, user.id))
        .map_or_else(|| author_name(cache, user), str::to_owned)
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
