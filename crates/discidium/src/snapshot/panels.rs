use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FriendsTab {
    #[default]
    Online,
    All,
    Pending,
    Add,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FriendItem {
    pub id: UserId,
    pub name: String,
    pub username: String,
    pub initials: String,
    pub avatar: Option<String>,
    pub status: Status,
    pub platforms: Platforms,
    pub tag: Option<ServerTag>,
    pub playing: Option<Playing>,
    pub activity: Option<StatusLine>,
    pub kind: RelationshipKind,
}

impl FriendItem {
    pub fn shown_in(&self, tab: FriendsTab) -> bool {
        match tab {
            FriendsTab::Online => {
                self.kind == RelationshipKind::Friend
                    && (self.status.active() || self.platforms.iter().next().is_some())
            }
            FriendsTab::Add => false,
            FriendsTab::All => self.kind == RelationshipKind::Friend,
            FriendsTab::Pending => matches!(
                self.kind,
                RelationshipKind::Incoming | RelationshipKind::Outgoing
            ),
        }
    }

    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        self.name.to_lowercase().contains(&query) || self.username.to_lowercase().contains(&query)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListStatus {
    Loading,
    Loaded,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelList<T> {
    pub rows: T,
    pub status: ListStatus,
}

impl<T> PanelList<Vec<T>> {
    pub(super) const fn new(rows: Vec<T>, loaded: bool, failed: bool) -> Self {
        let status = if failed {
            ListStatus::Failed
        } else if loaded {
            ListStatus::Loaded
        } else {
            ListStatus::Loading
        };
        Self { rows, status }
    }

    pub fn as_deref(&self) -> PanelList<&[T]> {
        PanelList {
            rows: &self.rows,
            status: self.status,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinItem {
    pub id: MessageId,
    pub author: String,
    pub author_color: Option<u32>,
    pub time: Moment,
    pub content: Rendered,
}

pub(super) fn pin_items(
    cache: &Cache,
    channel: ChannelId,
    today: &Today,
) -> PanelList<Vec<PinItem>> {
    let guild = cache.channel(channel).and_then(|channel| channel.guild_id);
    let lookup = CacheNames::new(cache, guild).with_times(today);
    let names = lookup.names();
    let pins = cache.pins(channel);
    PanelList::new(
        pins.unwrap_or_default()
            .iter()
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
                    time: today.moment(sent),
                    content: markdown::render_with(&message.content, &names),
                }
            })
            .collect(),
        pins.is_some(),
        cache.pins_failed(channel),
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Forum {
    pub can_post: bool,
    pub posts: PanelList<Vec<PostItem>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostItem {
    pub id: ChannelId,
    pub title: String,
    pub author: Option<String>,
    pub replies: u32,
    pub activity: String,
    pub tags: Vec<String>,
    pub unread: bool,
}

pub fn tag_label(tag: &discidium_core::model::ForumTag) -> String {
    match tag.emoji_name.as_deref().filter(|emoji| !emoji.is_ascii()) {
        Some(emoji) => format!("{emoji} {}", tag.name),
        None => tag.name.clone(),
    }
}

pub(super) fn post_items(cache: &Cache, forum: &Channel, today: &Today) -> Vec<PostItem> {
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
            activity: today.label(
                post.last_message_id
                    .unwrap_or(post.id.cast())
                    .timestamp_ms(),
            ),
            tags: forum
                .available_tags
                .iter()
                .filter(|tag| post.applied_tags.contains(&tag.id))
                .map(tag_label)
                .collect(),
            unread: cache.is_unread(post),
        })
        .collect()
}

pub(super) fn friend_items(cache: &Cache) -> Vec<FriendItem> {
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
            tag: user.server_tag(),
            playing: playing(cache, user.id),
            activity: activity::friend_line(cache, user.id),
            kind,
        })
        .collect()
}
