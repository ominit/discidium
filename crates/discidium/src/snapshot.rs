use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Instant;

use crate::clock::{Moment, Today};
use discidium_core::model::{
    Channel, ChannelId, ChannelKind, ClientStatus, GuildId, MessageId, Permissions,
    RelationshipKind, RoleId, ServerTag, Status, User, UserId,
};
use discidium_core::{Cache, GuildInfo, MemberCounts, MessageState, RailEntry};
use discidium_plugin::Face;

use crate::format::{Mentioned, Names, initials, parse_timestamp_ms, render_content};

use crate::markdown::{self, Rendered};

const GROUP_GAP_MS: u64 = 7 * 60 * 1000;
pub const AVATAR_SIZE: u16 = 96;
const PORTRAIT_SIZE: u16 = 160;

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

impl Person {
    pub fn new(user: &User) -> Self {
        Self {
            id: user.id,
            avatar: user.avatar_url(AVATAR_SIZE),
            name: user.display_name().to_owned(),
            initials: initials(user.display_name()),
            status: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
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

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FolderItem {
    pub id: i64,
    pub name: String,
    pub color: Option<u32>,
    pub guilds: Vec<GuildItem>,
    pub selected: bool,
    pub unread: bool,
    pub mentions: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RailKey {
    Guild(GuildId),
    Folder(i64),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Platforms(ClientStatus);

impl Platforms {
    pub fn iter(&self) -> impl Iterator<Item = (Platform, Status)> {
        [
            (Platform::Desktop, self.0.desktop),
            (Platform::Mobile, self.0.mobile),
            (Platform::Web, self.0.web),
            (Platform::Console, self.0.embedded),
        ]
        .into_iter()
        .filter_map(|(platform, status)| match status? {
            status @ (Status::Online | Status::Idle | Status::Dnd) => Some((platform, status)),
            Status::Offline | Status::Invisible | Status::Unknown => None,
        })
    }
}

impl Hash for Platforms {
    fn hash<H: Hasher>(&self, state: &mut H) {
        for (platform, status) in self.iter() {
            (platform, std::mem::discriminant(&status)).hash(state);
        }
    }
}

fn platforms(cache: &Cache, user: UserId) -> Platforms {
    cache
        .presence(user)
        .filter(|presence| !matches!(presence.status, Status::Offline | Status::Invisible))
        .map(|presence| Platforms(presence.client_status.clone()))
        .unwrap_or_default()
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
    pub bot: bool,
    pub depth: u8,
    pub selected: bool,
    pub openable: bool,
    pub status: Option<Status>,
    pub platforms: Platforms,
    pub unread: bool,
    pub mentions: u32,
    pub muted: bool,
    pub typing: bool,
    pub voice: Vec<VoiceUser>,
    pub call: Option<CallMark>,
    pub joinable: bool,
    pub capacity: Option<u32>,
    pub collapsed: bool,
    pub private: bool,
    pub tag: Option<ServerTag>,
    pub detail: Option<StatusLine>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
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
    MissedCall,
    Edit,
    Pin,
    Boost,
    Follow,
    Thread,
    Poll,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceUser {
    pub id: UserId,
    pub name: String,
    pub initials: String,
    pub avatar: Option<String>,
    pub portrait: Option<String>,
    pub muted: bool,
    pub deafened: bool,
    pub streaming: bool,
    pub camera: bool,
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
    pub supers: u32,
    pub me: bool,
    pub image: Option<String>,
    pub emoji: discidium_core::model::ReactionEmoji,
    pub reactors: Vec<Face>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageItem {
    pub id: MessageId,
    pub starter: bool,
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
    pub time: Moment,
    pub content: String,
    pub formatted: Rendered,
    pub media_link: Option<Rendered>,
    pub embeds: Vec<EmbedItem>,
    pub reactions: Vec<ReactionItem>,
    pub header: bool,
    pub edited: Option<String>,
    pub delivery: Delivery,
    pub attachments: Vec<AttachmentItem>,
    pub reply: Option<ReplyItem>,
    pub system: Option<SystemKind>,
    pub call: Option<CallAction>,
    pub reply_to: Option<MessageId>,
    pub stickers: Vec<(String, String)>,
    pub link: String,
    pub forwarded: bool,
    pub private: bool,
    pub blocked: u32,
    pub pinned: bool,
    pub poll: Option<PollItem>,
    pub thread: Option<ThreadItem>,
    pub components: Vec<ComponentItem>,
    pub platforms: Platforms,
    pub version: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ThreadItem {
    pub id: ChannelId,
    pub name: String,
    pub replies: u32,
    pub latest: Option<LatestReply>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LatestReply {
    pub author: String,
    pub color: Option<u32>,
    pub bot: bool,
    pub initials: String,
    pub seed: u64,
    pub avatar: Option<String>,
    pub text: String,
    pub media: bool,
    pub when: String,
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
    relative_times: Vec<i64>,
    has_reply_age: bool,
    pub history_loaded: bool,
    pub reached_start: bool,
    pub typing: Option<String>,
    pub can_send: bool,
    pub can_attach: bool,
    pub can_record: bool,
    pub can_poll: bool,
    pub forum: Option<Forum>,
    pub detached: bool,
    pub threadable: bool,
    pub can_pin: bool,
    pub can_moderate: bool,
    pub slowmode: Option<String>,
    pub silenced: Option<String>,
    pub joinable: bool,
    pub callable: bool,
    pub call: Option<CallView>,
    pub reaction_choices: Vec<ReactionChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelPerson {
    pub id: UserId,
    pub bot: bool,
    pub username: String,
    pub initials: String,
    pub avatar: Option<String>,
    pub status: Status,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub members: MemberRows,
    pub member_counts: Option<MemberCounts>,
    pub me: Option<Person>,
    pub home_selected: bool,
    pub home_mentions: u32,
    pub rail: Vec<RailItem>,
    pub direct: Vec<DirectItem>,
    pub profile: Option<ProfileView>,
    pub pins: Option<PanelList<Vec<PinItem>>>,
    pub friends: Vec<FriendItem>,
    pub custom_status: Option<String>,
    pub required_action: Option<String>,
    pub sidebar_title: String,
    pub typing_expires: Option<Instant>,
    pub channels: Vec<ChannelItem>,
    pub channel: Option<ChannelView>,
}

impl Snapshot {
    pub fn age_step(&self, now_ms: u64) -> Option<u64> {
        const SECOND: u64 = 1000;
        const MINUTE: u64 = 60 * SECOND;
        let Some(channel) = &self.channel else {
            return self
                .friends
                .iter()
                .any(|friend| !friend.playing.is_empty())
                .then_some(MINUTE);
        };
        if channel.relative_times.is_empty() {
            return channel.has_reply_age.then_some(MINUTE);
        }
        let now = i64::try_from(now_ms / SECOND).unwrap_or_default();
        let near = channel
            .relative_times
            .iter()
            .any(|at| at.abs_diff(now) <= 60);
        Some(if near { SECOND } else { MINUTE })
    }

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

#[cfg(test)]
fn build(cache: &Cache, focus: &Focus, now: Instant, today: &Today) -> Snapshot {
    assemble(cache, focus, now, today, None)
}

fn assemble(
    cache: &Cache,
    focus: &Focus,
    now: Instant,
    today: &Today,
    rows: Option<Vec<MessageItem>>,
) -> Snapshot {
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
        status: cache.presence(me.id).map(|presence| presence.status),
        ..Person::new(me)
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

    let now_ms = today.now_ms();
    let mut typing_expires = selected.and_then(|id| cache.typing_expires(id, now));
    let mut typing = |id| {
        let Some(until) = cache.typing_expires(id, now) else {
            return false;
        };
        typing_expires = Some(typing_expires.map_or(until, |next| next.min(until)));
        true
    };
    let (sidebar_title, channels) = match place {
        Place::Home => (
            "Direct Messages".to_owned(),
            cache
                .private_channels()
                .into_iter()
                .map(|channel| dm_item(cache, channel, selected, typing(channel.id)))
                .collect(),
        ),
        Place::Guild(guild) => (
            cache
                .guild(guild)
                .and_then(|guild| guild.name.clone())
                .unwrap_or_default(),
            listed_channels(cache, guild, selected, now_ms)
                .map(|entry| {
                    guild_item(
                        cache,
                        entry.channel,
                        entry.depth,
                        selected,
                        typing(entry.channel.id),
                    )
                })
                .collect(),
        ),
    };
    let channel = selected
        .and_then(|id| cache.channel(id))
        .map(|channel| channel_view(cache, channel, now, today, unread_from, show_blocked, rows));
    let (members, member_counts) = match place {
        Place::Guild(guild) => {
            let (items, counts) = cache.member_panel(guild, selected);
            (member_rows(cache, guild, items), counts)
        }
        Place::Home => (MemberRows::default(), None),
    };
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
        typing_expires,
        channels,
        channel,
    }
}

pub fn own_profile(cache: &Cache, today: &Today) -> Option<ProfileView> {
    profile_view(cache, None, cache.me()?.id, today)
}

fn listed_channels(
    cache: &Cache,
    guild: GuildId,
    selected: Option<ChannelId>,
    now_ms: u64,
) -> impl Iterator<Item = discidium_core::ChannelEntry<'_>> {
    cache
        .channel_entries_with_selection(guild, selected)
        .into_iter()
        .filter(move |entry| {
            let channel = entry.channel;
            if selected == Some(channel.id) {
                return true;
            }
            if channel.kind.is_thread() && !cache.is_listed(channel, now_ms) {
                return false;
            }
            !is_folded(cache, channel)
                || cache.mentions(channel.id) > 0
                || (channel.kind.has_text() && !cache.is_muted(channel) && cache.is_unread(channel))
        })
}

pub fn first_channel(cache: &Cache, guild: GuildId, now_ms: u64) -> Option<ChannelId> {
    let mut voice = None;
    for entry in listed_channels(cache, guild, None, now_ms) {
        let channel = entry.channel;
        if channel_look(channel) == ChannelLook::Voice {
            voice.get_or_insert(channel.id);
        } else if channel.kind.has_text() || channel.kind.has_posts() {
            return Some(channel.id);
        }
    }
    voice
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
        avatar: only.map_or_else(
            || channel.icon_url(AVATAR_SIZE),
            |user| user.avatar_url(AVATAR_SIZE),
        ),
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
    avatar: Lookup<'a, UserId>,
    today: Option<&'a Today>,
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
            avatar: Box::new(move |id| {
                cache.user(id).and_then(|user| user.avatar_url(AVATAR_SIZE))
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
            today: None,
        }
    }

    #[must_use]
    pub const fn with_times(mut self, today: &'a Today) -> Self {
        self.today = Some(today);
        self
    }

    pub fn names(&self) -> Names<'_> {
        Names {
            user: &*self.user,
            channel: &*self.channel,
            role: &*self.role,
            color: &*self.color,
            avatar: &*self.avatar,
            today: self.today,
        }
    }
}

fn dm_item(
    cache: &Cache,
    channel: &Channel,
    selected: Option<ChannelId>,
    typing: bool,
) -> ChannelItem {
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
        _ => (None, Platforms::default()),
    };
    ChannelItem {
        id: channel.id,
        avatar: match recipients.as_slice() {
            [only] => only.avatar_url(AVATAR_SIZE),
            _ => channel.icon_url(AVATAR_SIZE),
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
        bot: channel.kind == ChannelKind::Dm && matches!(recipients.as_slice(), [only] if only.bot),
        depth: 0,
        selected: selected == Some(channel.id),
        openable: true,
        status,
        platforms,
        unread: cache.is_unread(channel),
        mentions: cache.mentions(channel.id),
        muted: cache.is_channel_muted(channel.id),
        typing,
        voice: Vec::new(),
        call: calls::call_mark(cache, channel),
        joinable: false,
        capacity: None,
        collapsed: false,
        tag: match recipients.as_slice() {
            [only] => only.server_tag(),
            _ => None,
        },
        private: false,
        detail: match recipients.as_slice() {
            [only] => activity_line(cache, only.id),
            _ => Some(StatusLine::Words(match recipients.len() + 1 {
                1 => "1 member".to_owned(),
                count => format!("{count} members"),
            })),
        },
    }
}

fn guild_item(
    cache: &Cache,
    channel: &Channel,
    depth: u8,
    selected: Option<ChannelId>,
    typing: bool,
) -> ChannelItem {
    ChannelItem {
        id: channel.id,
        avatar: None,
        seed: channel.id.get(),
        label: channel.name.clone().unwrap_or_default(),
        look: channel_look(channel),
        bot: false,
        depth,
        selected: selected == Some(channel.id),
        openable: channel.kind.has_text() || channel.kind.has_posts(),
        status: None,
        platforms: Platforms::default(),
        unread: channel.kind.has_text() && !cache.is_muted(channel) && cache.is_unread(channel),
        mentions: cache.mentions(channel.id),
        muted: cache.is_channel_muted(channel.id),
        typing,
        collapsed: cache.is_collapsed(channel.id),
        private: is_private(channel),
        tag: None,
        detail: None,
        joinable: cache.can_join(channel),
        capacity: channel.user_limit.filter(|limit| *limit > 0),
        voice: cache
            .voice_members(channel)
            .into_iter()
            .map(|state| calls::voice_user(cache, channel.guild_id, state.user_id, Some(state)))
            .collect(),
        call: None,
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

mod activity;
mod calls;
mod components;
mod formatted;
mod media;
mod members;
pub use formatted::Formatted;
mod messages;
mod panels;
mod system;
mod tail;
#[cfg(test)]
mod tests;

pub(crate) use activity::listening;
pub use activity::{Doing, Playing, StatusLine, activity_line};
pub use calls::{CallAction, CallMark, CallView};
pub use components::{
    ButtonItem, ButtonTarget, ButtonTone, ComponentItem, PollAnswerItem, PollItem, votes,
};
use components::{component_items, deactivate, poll_item};
pub use media::{AttachmentItem, EmbedItem, Lightbox, Preview, SoundItem};
use media::{attachment_item, embed_item};
use members::member_rows;
pub use members::{MemberRow, MemberRows};
pub use messages::ReactionChoice;
use messages::{author_name, channel_view, person_name};
pub use panels::{
    Forum, FriendItem, FriendsTab, ListStatus, PanelList, PinItem, PostItem, tag_label,
};
use panels::{friend_items, pin_items, post_items};
mod profile;
pub use profile::ProfileView;
pub(crate) use profile::profile_view;
pub use tail::tail_images;
