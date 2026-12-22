use super::*;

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

pub(super) fn profile_view(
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

pub(super) fn pin_items(
    cache: &Cache,
    channel: ChannelId,
    today: &ZonedDateTime,
) -> Option<Vec<PinItem>> {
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

pub(super) fn post_items(cache: &Cache, forum: &Channel, today: &ZonedDateTime) -> Vec<PostItem> {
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
            kind,
        })
        .collect()
}
