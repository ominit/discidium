use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Instant;

use discidium_core::model::{
    Channel, ChannelId, ChannelKind, GuildId, MessageId, RelationshipKind, RoleId, Status, User,
    UserId,
};
use discidium_core::{Cache, GuildInfo, MessageState, RailEntry};
use jiff::ZonedDateTime;

use crate::format::{Names, day_label, initials, parse_timestamp_ms, render_content, time_label};

use crate::markdown::{self, Rendered};

const GROUP_GAP_MS: u64 = 7 * 60 * 1000;
const AVATAR_SIZE: u16 = 96;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Home,
    Guild(GuildId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub id: UserId,
    pub avatar: Option<String>,
    pub name: String,
    pub initials: String,
    pub status: Option<Status>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuildItem {
    pub id: GuildId,
    pub muted: bool,
    pub icon: Option<String>,
    pub name: String,
    pub initials: String,
    pub selected: bool,
    pub unread: bool,
    pub mentions: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FriendsTab {
    #[default]
    Online,
    All,
    Pending,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FriendItem {
    pub id: UserId,
    pub name: String,
    pub username: String,
    pub initials: String,
    pub avatar: Option<String>,
    pub status: Status,
    pub platforms: Vec<Platform>,
    pub kind: RelationshipKind,
}

impl FriendItem {
    pub fn shown_in(&self, tab: FriendsTab) -> bool {
        match tab {
            FriendsTab::Online => {
                self.kind == RelationshipKind::Friend
                    && !matches!(self.status, Status::Offline | Status::Invisible)
            }
            FriendsTab::All => self.kind == RelationshipKind::Friend,
            FriendsTab::Pending => matches!(
                self.kind,
                RelationshipKind::Incoming | RelationshipKind::Outgoing
            ),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderItem {
    pub id: i64,
    pub name: String,
    pub color: Option<u32>,
    pub guilds: Vec<GuildItem>,
    pub selected: bool,
    pub unread: bool,
    pub mentions: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RailItem {
    Guild(GuildItem),
    Folder(FolderItem),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Platform {
    Desktop,
    Mobile,
    Web,
    Console,
}

impl Platform {
    pub const fn glyph(self) -> &'static str {
        match self {
            Self::Desktop => "🖥",
            Self::Mobile => "📱",
            Self::Web => "🌐",
            Self::Console => "🎮",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Mobile => "mobile",
            Self::Web => "web",
            Self::Console => "console",
        }
    }
}

pub fn platforms(cache: &Cache, user: UserId) -> Vec<Platform> {
    let Some(presence) = cache.presence(user) else {
        return Vec::new();
    };
    let online = |status: Option<Status>| {
        status.is_some_and(|status| !matches!(status, Status::Offline | Status::Invisible))
    };
    let client = &presence.client_status;
    [
        (client.desktop, Platform::Desktop),
        (client.mobile, Platform::Mobile),
        (client.web, Platform::Web),
        (client.embedded, Platform::Console),
    ]
    .into_iter()
    .filter(|(status, _)| online(*status))
    .map(|(_, platform)| platform)
    .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelLook {
    Text,
    Voice,
    Category,
    Thread,
    Person,
    Group,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelItem {
    pub id: ChannelId,
    pub avatar: Option<String>,
    pub label: String,
    pub look: ChannelLook,
    pub depth: u8,
    pub selected: bool,
    pub openable: bool,
    pub status: Option<Status>,
    pub platforms: Vec<Platform>,
    pub unread: bool,
    pub mentions: u32,
    pub muted: bool,
    pub typing: bool,
    pub voice: Vec<VoiceUser>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceUser {
    pub id: UserId,
    pub name: String,
    pub initials: String,
    pub avatar: Option<String>,
    pub muted: bool,
    pub deafened: bool,
    pub streaming: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Delivery {
    Sent,
    Pending,
    Failed(String),
}

const QUICK_REACTIONS: [&str; 10] = ["👍", "👎", "❤️", "😂", "😮", "😢", "🎉", "🔥", "👀", "✅"];
const PICKER_CUSTOM: usize = 30;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReactionChoice {
    pub label: String,
    pub image: Option<String>,
    pub emoji: discidium_core::model::ReactionEmoji,
}

fn reaction_choices(cache: &Cache, guild: Option<GuildId>) -> Vec<ReactionChoice> {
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

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReactionItem {
    pub label: String,
    pub count: u32,
    pub me: bool,
    pub image: Option<String>,
    pub emoji: discidium_core::model::ReactionEmoji,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Preview {
    pub url: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AttachmentItem {
    pub name: String,
    pub url: String,
    pub size: String,
    pub preview: Option<Preview>,
    pub full: Option<Preview>,
    pub spoiler: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EmbedItem {
    pub color: Option<u32>,
    pub provider: Option<String>,
    pub author: Option<String>,
    pub title: Option<String>,
    pub description: Option<Rendered>,
    pub fields: Vec<(String, Rendered)>,
    pub footer: Option<String>,
    pub url: Option<String>,
    pub image: Option<Preview>,
    pub thumbnail: Option<Preview>,
    pub media_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageItem {
    pub id: MessageId,
    pub day: Option<String>,
    pub avatar: Option<String>,
    pub raw: String,
    pub own: bool,
    pub key: String,
    pub author: String,
    pub author_id: UserId,
    pub author_color: Option<u32>,
    pub mentioned: bool,
    pub new_divider: bool,

    pub initials: String,
    pub time: String,
    pub content: String,
    pub formatted: Rendered,
    pub embeds: Vec<EmbedItem>,
    pub reactions: Vec<ReactionItem>,
    pub header: bool,
    pub edited: bool,
    pub delivery: Delivery,
    pub attachments: Vec<AttachmentItem>,
    pub reply: Option<String>,
    pub reply_to: Option<MessageId>,
    pub clock: String,
    pub stickers: Vec<(String, String)>,
    pub link: String,
    pub platforms: Vec<Platform>,
    pub version: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelView {
    pub id: ChannelId,
    pub title: String,
    pub topic: Option<String>,
    pub placeholder: String,
    pub messages: Vec<MessageItem>,
    pub history_loaded: bool,
    pub reached_start: bool,
    pub typing: Option<String>,
    pub can_send: bool,
    pub forum: Option<Forum>,
    pub detached: bool,
    pub reaction_choices: Vec<ReactionChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemberRow {
    Group {
        key: String,
        label: String,
    },
    Member {
        id: UserId,
        name: String,
        initials: String,
        status: Status,
        avatar: Option<String>,
        color: Option<u32>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub members: Vec<MemberRow>,
    pub me: Option<Person>,
    pub home_selected: bool,
    pub home_mentions: u32,
    pub rail: Vec<RailItem>,
    pub profile: Option<ProfileView>,
    pub pins: Option<Option<Vec<PinItem>>>,
    pub friends: Vec<FriendItem>,
    pub custom_status: Option<String>,
    pub sidebar_title: String,
    pub channels: Vec<ChannelItem>,
    pub channel: Option<ChannelView>,
}

impl Snapshot {
    pub fn guilds(&self) -> impl Iterator<Item = &GuildItem> {
        self.rail.iter().flat_map(|item| match item {
            RailItem::Guild(guild) => std::slice::from_ref(guild),
            RailItem::Folder(folder) => folder.guilds.as_slice(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Focus {
    pub place: Place,
    pub channel: Option<ChannelId>,
    pub unread_from: Option<MessageId>,
    pub profile: Option<UserId>,
    pub pins: bool,
}

impl Focus {
    pub const fn at(place: Place, channel: Option<ChannelId>) -> Self {
        Self {
            place,
            channel,
            unread_from: None,
            profile: None,
            pins: false,
        }
    }
}

pub fn build(cache: &Cache, focus: &Focus, now: Instant, today: &ZonedDateTime) -> Snapshot {
    let Focus {
        place,
        channel: selected,
        unread_from,
        profile,
        pins,
    } = *focus;
    let guild_of = match place {
        Place::Guild(guild) => Some(guild),
        Place::Home => None,
    };
    let profile = profile.and_then(|user| profile_view(cache, guild_of, user, today));

    let me = cache.me().map(|me| Person {
        id: me.id,
        avatar: me.avatar_url(AVATAR_SIZE),
        name: me.display_name().to_owned(),
        initials: initials(me.display_name()),
        status: cache.presence(me.id).map(|presence| presence.status),
    });
    let rail_guild = |guild: &GuildInfo| {
        let name = guild
            .name
            .clone()
            .unwrap_or_else(|| "Unavailable server".to_owned());
        let (unread, mentions) = cache.guild_activity(guild.id);
        GuildItem {
            id: guild.id,
            muted: cache.is_guild_muted(guild.id),
            icon: guild.icon_url(AVATAR_SIZE),
            initials: initials(&name),
            name,
            selected: place == Place::Guild(guild.id),
            unread,
            mentions,
        }
    };
    let rail = cache
        .rail()
        .into_iter()
        .map(|entry| match entry {
            RailEntry::Guild(guild) => RailItem::Guild(rail_guild(guild)),
            RailEntry::Folder { folder, guilds } => {
                let guilds: Vec<GuildItem> = guilds.into_iter().map(rail_guild).collect();
                let name = folder.name.clone().unwrap_or_else(|| {
                    guilds
                        .iter()
                        .map(|guild| guild.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                });
                RailItem::Folder(FolderItem {
                    id: folder.id.unwrap_or_default(),
                    name,
                    color: folder.color,
                    selected: guilds.iter().any(|guild| guild.selected),
                    unread: guilds.iter().any(|guild| guild.unread),
                    mentions: guilds.iter().map(|guild| guild.mentions).sum(),
                    guilds,
                })
            }
        })
        .collect();

    let (sidebar_title, channels) = match place {
        Place::Home => (
            "Direct Messages".to_owned(),
            cache
                .private_channels()
                .into_iter()
                .map(|channel| dm_item(cache, channel, selected))
                .collect(),
        ),
        Place::Guild(guild) => (
            cache
                .guild(guild)
                .and_then(|guild| guild.name.clone())
                .unwrap_or_default(),
            cache
                .channel_entries(guild)
                .into_iter()
                .map(|entry| guild_item(cache, entry.channel, entry.depth, selected))
                .collect(),
        ),
    };
    let channel = selected
        .and_then(|id| cache.channel(id))
        .map(|channel| channel_view(cache, channel, now, today, unread_from));
    let members = match place {
        Place::Guild(guild) => member_rows(cache, guild),
        Place::Home => Vec::new(),
    };
    let home_mentions = cache
        .private_channels()
        .into_iter()
        .map(|channel| cache.mentions(channel.id))
        .sum();
    Snapshot {
        me,
        home_selected: place == Place::Home,
        home_mentions,
        members,
        rail,
        profile,
        pins: pins
            .then(|| selected.map(|channel| pin_items(cache, channel, today)))
            .flatten(),
        friends: if place == Place::Home {
            friend_items(cache)
        } else {
            Vec::new()
        },
        custom_status: cache.custom_status().map(str::to_owned),
        sidebar_title,
        channels,
        channel,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileView {
    pub id: UserId,
    pub name: String,
    pub username: String,
    pub initials: String,
    pub avatar: Option<String>,
    pub status: Status,
    pub platforms: Vec<Platform>,
    pub roles: Vec<(String, Option<u32>)>,
    pub created: String,
    pub bot: bool,
    pub own: bool,
    pub relationship: Option<RelationshipKind>,
}

fn profile_view(
    cache: &Cache,
    guild: Option<GuildId>,
    id: UserId,
    today: &ZonedDateTime,
) -> Option<ProfileView> {
    let user = cache.user(id)?;
    let name = guild
        .and_then(|guild| cache.nickname(guild, id))
        .unwrap_or_else(|| user.display_name())
        .to_owned();
    Some(ProfileView {
        id,
        initials: initials(&name),
        name,
        username: user.username.clone(),
        avatar: user.avatar_url(AVATAR_SIZE),
        status: cache
            .presence(id)
            .map_or(Status::Offline, |presence| presence.status),
        platforms: platforms(cache, id),
        roles: guild
            .map(|guild| {
                cache
                    .member_roles(guild, id)
                    .into_iter()
                    .map(|role| (role.name.clone(), (role.color != 0).then_some(role.color)))
                    .collect()
            })
            .unwrap_or_default(),
        created: day_label(id.timestamp_ms(), today),
        bot: user.bot,
        own: cache.me().is_some_and(|me| me.id == id),
        relationship: cache.relationship(id),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinItem {
    pub id: MessageId,
    pub author: String,
    pub author_color: Option<u32>,
    pub time: String,
    pub content: Rendered,
}

fn pin_items(cache: &Cache, channel: ChannelId, today: &ZonedDateTime) -> Option<Vec<PinItem>> {
    let guild = cache.channel(channel).and_then(|channel| channel.guild_id);
    let lookup = CacheNames::new(cache, guild);
    let names = lookup.names();
    let pins = cache.pins(channel)?;
    Some(
        pins.iter()
            .map(|message| {
                let author = guild
                    .and_then(|guild| cache.nickname(guild, message.author.id))
                    .map_or_else(|| author_name(cache, &message.author), str::to_owned);
                let sent = parse_timestamp_ms(&message.timestamp)
                    .unwrap_or_else(|| message.id.timestamp_ms());
                PinItem {
                    id: message.id,
                    author,
                    author_color: guild
                        .and_then(|guild| cache.role_color(guild, message.author.id)),
                    time: time_label(sent, today),
                    content: markdown::render_with(&message.content, &names),
                }
            })
            .collect(),
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Forum {
    pub loaded: bool,
    pub posts: Vec<PostItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostItem {
    pub id: ChannelId,
    pub title: String,
    pub author: Option<String>,
    pub replies: u32,
    pub activity: String,
    pub unread: bool,
}

fn post_items(cache: &Cache, forum: &Channel, today: &ZonedDateTime) -> Vec<PostItem> {
    cache
        .forum_posts(forum)
        .into_iter()
        .map(|post| PostItem {
            id: post.id,
            title: post.name.clone().unwrap_or_default(),
            author: post.owner_id.map(|owner| {
                forum
                    .guild_id
                    .and_then(|guild| cache.nickname(guild, owner))
                    .or_else(|| cache.user(owner).map(User::display_name))
                    .unwrap_or("someone")
                    .to_owned()
            }),
            replies: post.message_count.unwrap_or_default(),
            activity: time_label(
                post.last_message_id
                    .unwrap_or(post.id.cast())
                    .timestamp_ms(),
                today,
            ),
            unread: cache.is_unread(post),
        })
        .collect()
}

fn friend_items(cache: &Cache) -> Vec<FriendItem> {
    cache
        .relationships()
        .into_iter()
        .filter(|(_, kind)| *kind != RelationshipKind::Blocked)
        .map(|(user, kind)| FriendItem {
            id: user.id,
            name: user.display_name().to_owned(),
            username: user.username.clone(),
            initials: initials(user.display_name()),
            avatar: user.avatar_url(AVATAR_SIZE),
            status: cache
                .presence(user.id)
                .map_or(Status::Offline, |presence| presence.status),
            platforms: platforms(cache, user.id),
            kind,
        })
        .collect()
}

type Lookup<'a, T> = Box<dyn Fn(T) -> Option<String> + 'a>;

pub struct CacheNames<'a> {
    user: Lookup<'a, UserId>,
    channel: Lookup<'a, ChannelId>,
    role: Lookup<'a, RoleId>,
}

impl<'a> CacheNames<'a> {
    pub fn new(cache: &'a Cache, guild: Option<GuildId>) -> Self {
        Self {
            user: Box::new(move |id| {
                guild
                    .and_then(|guild| cache.nickname(guild, id))
                    .map(str::to_owned)
                    .or_else(|| cache.user(id).map(|user| user.display_name().to_owned()))
            }),
            channel: Box::new(move |id| {
                cache
                    .channel(id)
                    .map(|channel| cache.channel_label(channel))
            }),
            role: Box::new(move |id| {
                guild
                    .and_then(|guild| cache.guild(guild))
                    .and_then(|info| info.roles.iter().find(|role| role.id == id))
                    .map(|role| role.name.clone())
            }),
        }
    }

    pub fn names(&self) -> Names<'_> {
        Names {
            user: &*self.user,
            channel: &*self.channel,
            role: &*self.role,
        }
    }
}

fn dm_item(cache: &Cache, channel: &Channel, selected: Option<ChannelId>) -> ChannelItem {
    let recipients = cache.recipients(channel);
    let (status, platforms) = match recipients.as_slice() {
        [only] => (
            Some(
                cache
                    .presence(only.id)
                    .map_or(Status::Offline, |presence| presence.status),
            ),
            platforms(cache, only.id),
        ),
        _ => (None, Vec::new()),
    };
    ChannelItem {
        id: channel.id,
        avatar: match recipients.as_slice() {
            [only] => only.avatar_url(AVATAR_SIZE),
            _ => None,
        },
        label: cache.channel_label(channel),
        look: if channel.kind == ChannelKind::GroupDm {
            ChannelLook::Group
        } else {
            ChannelLook::Person
        },
        depth: 0,
        selected: selected == Some(channel.id),
        openable: true,
        status,
        platforms,
        unread: cache.is_unread(channel),
        mentions: cache.mentions(channel.id),
        muted: cache.is_channel_muted(channel.id),
        typing: !cache.typing(channel.id, Instant::now()).is_empty(),
        voice: Vec::new(),
    }
}

fn guild_item(
    cache: &Cache,
    channel: &Channel,
    depth: u8,
    selected: Option<ChannelId>,
) -> ChannelItem {
    let look = match channel.kind {
        ChannelKind::Category => ChannelLook::Category,
        ChannelKind::Voice | ChannelKind::Stage => ChannelLook::Voice,
        ChannelKind::AnnouncementThread
        | ChannelKind::PublicThread
        | ChannelKind::PrivateThread => ChannelLook::Thread,
        ChannelKind::Text
        | ChannelKind::Dm
        | ChannelKind::GroupDm
        | ChannelKind::Announcement
        | ChannelKind::Directory
        | ChannelKind::Forum
        | ChannelKind::Media
        | ChannelKind::Unknown(_) => ChannelLook::Text,
    };
    ChannelItem {
        id: channel.id,
        avatar: None,
        label: channel.name.clone().unwrap_or_default(),
        look,
        depth,
        selected: selected == Some(channel.id),
        openable: channel.kind.has_text() || channel.kind.has_posts(),
        status: None,
        platforms: Vec::new(),
        unread: channel.kind.has_text() && !cache.is_muted(channel) && cache.is_unread(channel),
        mentions: cache.mentions(channel.id),
        muted: cache.is_channel_muted(channel.id),
        typing: !cache.typing(channel.id, Instant::now()).is_empty(),
        voice: cache
            .voice_members(channel)
            .into_iter()
            .map(|state| {
                let user = cache.user(state.user_id);
                let name = channel
                    .guild_id
                    .and_then(|guild| cache.nickname(guild, state.user_id))
                    .or_else(|| user.map(User::display_name))
                    .unwrap_or("someone")
                    .to_owned();
                VoiceUser {
                    id: state.user_id,
                    initials: initials(&name),
                    name,
                    avatar: user.and_then(|user| user.avatar_url(AVATAR_SIZE)),
                    muted: state.muted(),
                    deafened: state.deafened(),
                    streaming: state.streaming(),
                }
            })
            .collect(),
    }
}

fn channel_view(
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

        typing,
    }
}

const PREVIEW_WIDTH: u32 = 400;
const PREVIEW_HEIGHT: u32 = 300;

const FULL_WIDTH: u32 = 960;
const FULL_HEIGHT: u32 = 560;

fn fit_preview(width: u32, height: u32) -> (u32, u32) {
    fit(width, height, PREVIEW_WIDTH, PREVIEW_HEIGHT)
}

fn fit(width: u32, height: u32, max_width: u32, max_height: u32) -> (u32, u32) {
    if width <= max_width && height <= max_height {
        return (width, height);
    }
    let (width, height) = (u64::from(width), u64::from(height));
    let (fitted_width, fitted_height) =
        if width * u64::from(max_height) >= height * u64::from(max_width) {
            (u64::from(max_width), height * u64::from(max_width) / width)
        } else {
            (
                width * u64::from(max_height) / height,
                u64::from(max_height),
            )
        };
    let clamp = |side: u64| u32::try_from(side.max(1)).unwrap_or(max_width);
    (clamp(fitted_width), clamp(fitted_height))
}

fn sized(base: &str, (width, height): (u32, u32)) -> Preview {
    let joiner = if base.contains('?') { '&' } else { '?' };
    Preview {
        url: format!("{base}{joiner}width={}&height={}", width * 2, height * 2),
        width,
        height,
    }
}

fn attachment_item(attachment: &discidium_core::model::Attachment) -> AttachmentItem {
    let is_image = attachment
        .content_type
        .as_deref()
        .is_some_and(|kind| kind.starts_with("image/"));
    let base = attachment.proxy_url.as_deref().unwrap_or(&attachment.url);
    let (preview, full) = match (is_image, attachment.width, attachment.height) {
        (true, Some(width), Some(height)) if width > 0 && height > 0 => (
            Some(sized(base, fit_preview(width, height))),
            Some(sized(base, fit(width, height, FULL_WIDTH, FULL_HEIGHT))),
        ),
        _ => (None, None),
    };
    AttachmentItem {
        name: attachment.filename.clone(),
        url: attachment.url.clone(),
        spoiler: attachment.filename.starts_with("SPOILER_"),
        size: crate::format::file_size(attachment.size),

        preview,
        full,
    }
}

fn media_preview(media: &serde_json::Value) -> Option<Preview> {
    let size = |name: &str| {
        media
            .get(name)
            .and_then(serde_json::Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
            .filter(|value| *value > 0)
    };
    let base = media
        .get("proxy_url")
        .or_else(|| media.get("url"))
        .and_then(serde_json::Value::as_str)
        .filter(|url| url.starts_with("https://"))?;
    Some(sized(base, fit_preview(size("width")?, size("height")?)))
}

fn embed_item(embed: &serde_json::Value) -> Option<EmbedItem> {
    let text = |pointer: &str| {
        embed
            .pointer(pointer)
            .and_then(serde_json::Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let fields: Vec<(String, Rendered)> = embed
        .get("fields")
        .and_then(serde_json::Value::as_array)
        .map(|fields| {
            fields
                .iter()
                .filter_map(|field| {
                    let name = field.get("name")?.as_str()?.to_owned();
                    let value = field.get("value")?.as_str()?;
                    Some((name, markdown::render(value)))
                })
                .collect()
        })
        .unwrap_or_default();
    let item = EmbedItem {
        color: embed
            .get("color")
            .and_then(serde_json::Value::as_u64)
            .and_then(|color| u32::try_from(color).ok()),
        provider: text("/provider/name"),
        author: text("/author/name"),
        title: text("/title"),
        description: text("/description").map(|description| markdown::render(&description)),
        fields,
        footer: text("/footer/text"),
        url: text("/url").filter(|url| url.starts_with("https://") || url.starts_with("http://")),
        image: embed.get("image").and_then(media_preview),
        thumbnail: embed.get("thumbnail").and_then(media_preview),
        media_only: matches!(
            embed.get("type").and_then(serde_json::Value::as_str),
            Some("image" | "gifv")
        ),
    };
    let empty = item.title.is_none()
        && item.description.is_none()
        && item.author.is_none()
        && item.fields.is_empty()
        && item.image.is_none()
        && item.thumbnail.is_none();
    (!empty).then_some(item)
}

fn member_rows(cache: &Cache, guild: GuildId) -> Vec<MemberRow> {
    let roles = cache
        .guild(guild)
        .map(|info| info.roles.as_slice())
        .unwrap_or_default();
    cache
        .member_list(guild)
        .into_iter()
        .map(|item| match item {
            discidium_core::model::ListItem::Group(group) => {
                let name = match group.id.as_str() {
                    "online" => "Online".to_owned(),
                    "offline" => "Offline".to_owned(),
                    "members" => "Members".to_owned(),
                    other => roles
                        .iter()
                        .find(|role| role.id.to_string() == other)
                        .map_or_else(|| "Members".to_owned(), |role| role.name.clone()),
                };
                MemberRow::Group {
                    key: format!("group-{}", group.id),
                    label: format!("{} — {}", name.to_uppercase(), group.count),
                }
            }
            discidium_core::model::ListItem::Member(member) => {
                let name = member
                    .nick
                    .clone()
                    .unwrap_or_else(|| member.user.display_name().to_owned());
                MemberRow::Member {
                    color: cache.role_color(guild, member.user.id),
                    id: member.user.id,

                    initials: initials(&name),
                    name,
                    status: cache
                        .presence(member.user.id)
                        .map_or(Status::Offline, |presence| presence.status),
                    avatar: member.user.avatar_url(AVATAR_SIZE),
                }
            }
        })
        .collect()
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

fn author_name(cache: &Cache, author: &User) -> String {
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

#[cfg(test)]
mod tests;
