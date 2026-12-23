use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Instant;

use discidium_core::model::{
    Channel, ChannelId, ChannelKind, GuildId, MessageId, Permissions, RelationshipKind, RoleId,
    ServerTag, Status, User, UserId,
};
use discidium_core::{Cache, GuildInfo, MemberCounts, MessageState, RailEntry};
use jiff::ZonedDateTime;

use crate::format::{
    Mentioned, Names, day_label, initials, parse_timestamp_ms, render_content, time_label,
};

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
    pub alerts: u8,
    pub icon: Option<String>,
    pub name: String,
    pub initials: String,
    pub selected: bool,
    pub unread: bool,
    pub mentions: u32,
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
    pub const fn glyph(self) -> &'static rune::Icon {
        match self {
            Self::Desktop => &crate::icons::DESKTOP,
            Self::Mobile => &crate::icons::MOBILE,
            Self::Web => &crate::icons::WEB,
            Self::Console => &crate::icons::CONSOLE,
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
    Announcement,
    Forum,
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
    pub seed: u64,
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
    pub collapsed: bool,
    pub private: bool,
    pub tag: Option<ServerTag>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectItem {
    pub id: ChannelId,
    pub name: String,
    pub initials: String,
    pub seed: u64,
    pub avatar: Option<String>,
    pub mentions: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReplyItem {
    pub author: Option<String>,
    pub color: Option<u32>,
    pub initials: String,
    pub seed: u64,
    pub avatar: Option<String>,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SystemKind {
    Arrive,
    Leave,
    Call,
    Edit,
    Pin,
    Boost,
    Follow,
    Thread,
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

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReactionItem {
    pub label: String,
    pub count: u32,
    pub me: bool,
    pub image: Option<String>,
    pub emoji: discidium_core::model::ReactionEmoji,
    pub reactors: Vec<Reactor>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Reactor {
    pub id: UserId,
    pub name: String,
    pub initials: String,
    pub avatar: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageItem {
    pub id: MessageId,
    pub day: Option<String>,
    pub avatar: Option<String>,
    pub raw: String,
    pub own: bool,
    pub bot: bool,
    pub key: String,
    pub author: String,
    pub author_id: UserId,
    pub author_tag: Option<ServerTag>,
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
    pub reply: Option<ReplyItem>,
    pub system: Option<SystemKind>,
    pub reply_to: Option<MessageId>,
    pub clock: String,
    pub stickers: Vec<(String, String)>,
    pub link: String,
    pub forwarded: bool,
    pub private: bool,
    pub blocked: u32,
    pub pinned: bool,
    pub poll: Option<PollItem>,
    pub components: Vec<ComponentItem>,
    pub platforms: Vec<Platform>,
    pub version: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelView {
    pub id: ChannelId,
    pub title: String,
    pub look: ChannelLook,
    pub private: bool,
    pub parent: Option<(ChannelId, String)>,
    pub person: Option<ChannelPerson>,
    pub topic: Option<String>,
    pub placeholder: String,
    pub messages: Vec<MessageItem>,
    pub history_loaded: bool,
    pub reached_start: bool,
    pub typing: Option<String>,
    pub can_send: bool,
    pub can_attach: bool,
    pub forum: Option<Forum>,
    pub detached: bool,
    pub threadable: bool,
    pub can_pin: bool,
    pub can_moderate: bool,
    pub slowmode: Option<String>,
    pub joinable: bool,
    pub reaction_choices: Vec<ReactionChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelPerson {
    pub id: UserId,
    pub username: String,
    pub initials: String,
    pub avatar: Option<String>,
    pub status: Status,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemberRow {
    Note(&'static str),
    Group {
        key: String,
        label: String,
        color: Option<u32>,
    },
    Member {
        id: UserId,
        name: String,
        initials: String,
        status: Status,
        avatar: Option<String>,
        color: Option<u32>,
        tag: Option<ServerTag>,
        activity: Option<String>,
        owner: bool,
        bot: bool,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub members: Vec<MemberRow>,
    pub member_counts: Option<MemberCounts>,
    pub me: Option<Person>,
    pub home_selected: bool,
    pub home_mentions: u32,
    pub rail: Vec<RailItem>,
    pub direct: Vec<DirectItem>,
    pub profile: Option<ProfileView>,
    pub pins: Option<Option<Vec<PinItem>>>,
    pub friends: Vec<FriendItem>,
    pub custom_status: Option<String>,
    pub required_action: Option<String>,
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
    pub show_blocked: bool,
}

impl Focus {
    pub const fn at(place: Place, channel: Option<ChannelId>) -> Self {
        Self {
            place,
            channel,
            unread_from: None,
            profile: None,
            pins: false,
            show_blocked: false,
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
        show_blocked,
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
            alerts: cache.guild_alerts(guild.id),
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
                .map(|entry| {
                    (
                        guild_item(cache, entry.channel, entry.depth, selected),
                        entry.channel,
                    )
                })
                .filter(|(item, channel)| {
                    item.selected || item.unread || item.mentions > 0 || !is_folded(cache, channel)
                })
                .map(|(item, _)| item)
                .collect(),
        ),
    };
    let channel = selected
        .and_then(|id| cache.channel(id))
        .map(|channel| channel_view(cache, channel, now, today, unread_from, show_blocked));
    let members = match place {
        Place::Guild(guild) => member_rows(cache, guild),
        Place::Home => Vec::new(),
    };
    let member_counts = guild_of.and_then(|guild| cache.member_counts(guild));
    let direct: Vec<DirectItem> = cache
        .private_channels()
        .into_iter()
        .filter(|channel| cache.mentions(channel.id) > 0)
        .map(|channel| direct_item(cache, channel))
        .collect();
    let home_mentions = direct.iter().map(|item| item.mentions).sum();
    Snapshot {
        me,
        home_selected: place == Place::Home,
        home_mentions,
        member_counts,
        members,
        rail,
        direct,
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
        required_action: cache.required_action().map(str::to_owned),
        sidebar_title,
        channels,
        channel,
    }
}

fn is_folded(cache: &Cache, channel: &Channel) -> bool {
    let Some(parent) = channel.parent_id else {
        return false;
    };
    if !channel.kind.is_thread() {
        return cache.is_collapsed(parent);
    }
    cache
        .channel(parent)
        .and_then(|channel| channel.parent_id)
        .is_some_and(|category| cache.is_collapsed(category))
}

fn direct_item(cache: &Cache, channel: &Channel) -> DirectItem {
    let name = cache.channel_label(channel);
    let recipients = cache.recipients(channel);
    let only = match recipients.as_slice() {
        [only] => Some(*only),
        _ => None,
    };
    DirectItem {
        id: channel.id,
        initials: initials(&name),
        seed: only.map_or(channel.id.get(), |user| user.id.get()),
        avatar: only.and_then(|user| user.avatar_url(AVATAR_SIZE)),
        mentions: cache.mentions(channel.id),
        name,
    }
}

fn is_private(channel: &Channel) -> bool {
    channel.guild_id.is_some_and(|guild| {
        channel.permission_overwrites.iter().any(|overwrite| {
            overwrite.id.get() == guild.get() && overwrite.deny.contains(Permissions::VIEW_CHANNEL)
        })
    })
}

type Lookup<'a, T> = Box<dyn Fn(T) -> Option<String> + 'a>;

pub struct CacheNames<'a> {
    user: Lookup<'a, UserId>,
    channel: Lookup<'a, ChannelId>,
    role: Lookup<'a, RoleId>,
    color: Box<dyn Fn(Mentioned) -> Option<u32> + 'a>,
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
            color: Box::new(move |mentioned| {
                let guild = guild?;
                match mentioned {
                    Mentioned::Person(id) => cache.role_color(guild, id),
                    Mentioned::Role(id) => cache
                        .guild(guild)?
                        .roles
                        .iter()
                        .find(|role| role.id == id)
                        .map(|role| role.color)
                        .filter(|color| *color != 0),
                }
            }),
        }
    }

    pub fn names(&self) -> Names<'_> {
        Names {
            user: &*self.user,
            channel: &*self.channel,
            role: &*self.role,
            color: &*self.color,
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
        seed: match recipients.as_slice() {
            [only] => only.id.get(),
            _ => channel.id.get(),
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
        collapsed: false,
        tag: match recipients.as_slice() {
            [only] => only.server_tag(),
            _ => None,
        },
        private: false,
        detail: match recipients.as_slice() {
            [only] => activity_line(cache, only.id),
            _ => Some(match recipients.len() + 1 {
                1 => "1 member".to_owned(),
                count => format!("{count} members"),
            }),
        },
    }
}

fn guild_item(
    cache: &Cache,
    channel: &Channel,
    depth: u8,
    selected: Option<ChannelId>,
) -> ChannelItem {
    ChannelItem {
        id: channel.id,
        avatar: None,
        seed: channel.id.get(),
        label: channel.name.clone().unwrap_or_default(),
        look: channel_look(channel),
        depth,
        selected: selected == Some(channel.id),
        openable: channel.kind.has_text() || channel.kind.has_posts(),
        status: None,
        platforms: Vec::new(),
        unread: channel.kind.has_text() && !cache.is_muted(channel) && cache.is_unread(channel),
        mentions: cache.mentions(channel.id),
        muted: cache.is_channel_muted(channel.id),
        typing: !cache.typing(channel.id, Instant::now()).is_empty(),
        collapsed: cache.is_collapsed(channel.id),
        private: is_private(channel),
        tag: None,
        detail: None,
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

pub const fn channel_look(channel: &Channel) -> ChannelLook {
    match channel.kind {
        ChannelKind::Category => ChannelLook::Category,
        ChannelKind::Voice | ChannelKind::Stage => ChannelLook::Voice,
        ChannelKind::AnnouncementThread
        | ChannelKind::PublicThread
        | ChannelKind::PrivateThread => ChannelLook::Thread,
        ChannelKind::Announcement => ChannelLook::Announcement,
        ChannelKind::Forum | ChannelKind::Media => ChannelLook::Forum,
        ChannelKind::Dm => ChannelLook::Person,
        ChannelKind::GroupDm => ChannelLook::Group,
        ChannelKind::Text | ChannelKind::Directory | ChannelKind::Unknown(_) => ChannelLook::Text,
    }
}

const MEMBERS_HIDDEN: &str = "This bot can't see who's in the server. Turn on Server Members Intent for it in the Discord developer portal, then log in again.";

fn member_rows(cache: &Cache, guild: GuildId) -> Vec<MemberRow> {
    let roles = cache
        .guild(guild)
        .map(|info| info.roles.as_slice())
        .unwrap_or_default();
    let owner = cache.guild(guild).and_then(|info| info.owner_id);
    let access = cache.bot_access();
    let unknown_status = if access.is_some_and(|access| !access.presences) {
        Status::Unknown
    } else {
        Status::Offline
    };
    let rows = cache.member_list(guild).into_iter().map(|item| match item {
        discidium_core::model::ListItem::Group(group) => {
            let role = roles.iter().find(|role| role.id.to_string() == group.id);
            let name = match group.id.as_str() {
                "online" => "Online".to_owned(),
                "offline" => "Offline".to_owned(),
                _ => role.map_or_else(|| "Members".to_owned(), |role| role.name.clone()),
            };
            MemberRow::Group {
                color: role.map(|role| role.color).filter(|color| *color != 0),
                key: format!("group-{}", group.id),
                label: format!("{name} ({})", group.count),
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
                    .map_or(unknown_status, |presence| presence.status),
                avatar: member.user.avatar_url(AVATAR_SIZE),
                tag: member.user.server_tag(),
                activity: activity_line(cache, member.user.id),
                owner: owner == Some(member.user.id),
                bot: member.user.bot,
            }
        }
    });
    let note = access
        .filter(|access| !access.members)
        .map(|_| MemberRow::Note(MEMBERS_HIDDEN));
    note.into_iter().chain(rows).collect()
}

mod activity;
mod components;
mod media;
mod messages;
mod panels;
#[cfg(test)]
mod tests;

pub use activity::{Playing, activity_line, playing};
pub use components::{ButtonItem, ButtonTarget, ButtonTone, ComponentItem, PollItem};
use components::{component_items, deactivate, poll_item};
#[cfg(test)]
use media::fit_preview;
pub use media::{AttachmentItem, EmbedItem, Preview};
use media::{attachment_item, embed_item};
pub use messages::ReactionChoice;
use messages::{author_name, channel_view};
pub use panels::{Forum, FriendItem, FriendsTab, PinItem, PostItem, ProfileView};
use panels::{friend_items, pin_items, post_items, profile_view};
