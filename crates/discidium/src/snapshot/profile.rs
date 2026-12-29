use discidium_core::model::Profile;

use super::activity::{all_playing, custom_status};
use super::*;
use crate::images::AVATAR_PT;

const PICTURE_SIZE: u16 = 256;
const BANNER_SIZE: u16 = 1024;
const PICTURE_PT: f32 = 120.0;
const BANNER_PT: f32 = 600.0;
const ART_PT: f32 = 64.0;
const BADGE_PT: f32 = 24.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileView {
    pub id: UserId,
    pub name: String,
    pub username: String,
    pub tag: Option<ServerTag>,
    pub initials: String,
    pub picture: Option<String>,
    pub small_picture: Option<String>,
    pub banner: Option<String>,
    pub accent: Option<u32>,
    pub theme: Option<[u32; 2]>,
    pub status: Option<Status>,
    pub platforms: Vec<Platform>,
    pub roles: Vec<(String, Option<u32>)>,
    pub created: String,
    pub bot: bool,
    pub own: bool,
    pub can_block: bool,
    pub can_message: bool,
    pub manageable: bool,
    pub relationship: Option<RelationshipKind>,
    pub pronouns: Option<String>,
    pub bio: Option<Rendered>,
    pub custom_status: Option<String>,
    pub playing: Vec<Playing>,
    pub badges: Vec<Badge>,
    pub mutual_servers: Vec<MutualServer>,
    pub every_server_known: bool,
    pub mutual_friends: Vec<MutualFriend>,
    pub connections: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Badge {
    pub label: String,
    pub icon: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MutualServer {
    pub id: GuildId,
    pub name: String,
    pub initials: String,
    pub icon: Option<String>,
    pub nickname: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MutualFriend {
    pub id: UserId,
    pub name: String,
    pub username: String,
    pub initials: String,
    pub avatar: Option<String>,
    pub status: Status,
}

impl ProfileView {
    pub fn images(&self) -> impl Iterator<Item = (String, f32)> {
        let small = self
            .mutual_friends
            .iter()
            .map(|friend| &friend.avatar)
            .chain(self.mutual_servers.iter().map(|server| &server.icon))
            .map(|url| (url, AVATAR_PT));
        [(&self.picture, PICTURE_PT), (&self.banner, BANNER_PT)]
            .into_iter()
            .chain(self.playing.iter().map(|playing| (&playing.image, ART_PT)))
            .chain(self.badges.iter().map(|badge| (&badge.icon, BADGE_PT)))
            .chain(small)
            .filter_map(|(url, size)| Some((url.clone()?, size)))
    }
}

pub(super) fn profile_view(
    cache: &Cache,
    guild: Option<GuildId>,
    id: UserId,
    today: &Today,
) -> Option<ProfileView> {
    let user = cache.user(id)?;
    let name = guild
        .and_then(|guild| cache.nickname(guild, id))
        .unwrap_or_else(|| user.display_name())
        .to_owned();
    let details = cache.profile(id, guild);
    let lookup = CacheNames::new(cache, guild).with_times(today);
    let names = lookup.names();
    let own = cache.me().is_some_and(|me| me.id == id);
    let as_bot = cache.me().is_some_and(|me| me.bot);
    let relationship = cache.relationship(id);
    let hidden = cache
        .bot_access()
        .is_some_and(|access| as_bot && !access.presences);
    Some(ProfileView {
        id,
        initials: initials(&name),
        name,
        tag: user.server_tag(),
        username: user.handle(),
        picture: user.avatar_url(PICTURE_SIZE),
        small_picture: user.avatar_url(AVATAR_SIZE),
        banner: details.and_then(|details| details.banner_url(id, guild, BANNER_SIZE)),
        accent: details.and_then(Profile::accent_color),
        theme: details.and_then(Profile::theme_colors),
        status: (!hidden).then(|| {
            cache
                .presence(id)
                .map_or(Status::Offline, |presence| presence.status)
        }),
        platforms: platforms(cache, id),
        custom_status: custom_status(cache, id),
        playing: all_playing(cache, id),
        roles: guild
            .map(|guild| {
                cache
                    .member_roles(guild, id)
                    .into_iter()
                    .map(|role| (role.name.clone(), (role.color != 0).then_some(role.color)))
                    .collect()
            })
            .unwrap_or_default(),
        created: today.day(id.timestamp_ms()),
        bot: user.bot,
        own,
        can_block: !own && !as_bot && cache.me().is_some(),
        can_message: !own
            && !(as_bot && user.bot)
            && relationship != Some(RelationshipKind::Blocked),
        manageable: guild.is_some_and(|guild| cache.member_powers(guild, id).any()),
        relationship,
        pronouns: details
            .and_then(|details| details.pronouns())
            .map(str::to_owned),
        bio: details
            .and_then(|details| details.bio())
            .map(|bio| markdown::render_with(bio, &names)),
        badges: details
            .iter()
            .flat_map(|details| &details.badges)
            .map(|badge| Badge {
                label: badge.description.clone(),
                icon: badge.icon_url(),
            })
            .collect(),
        mutual_servers: if own {
            Vec::new()
        } else {
            mutual_servers(cache, details, id, as_bot)
        },
        every_server_known: !as_bot || cache.knows_every_member(),
        mutual_friends: details
            .iter()
            .filter(|_| !own)
            .flat_map(|details| &details.mutual_friends)
            .map(|friend| MutualFriend {
                id: friend.id,
                name: friend.display_name().to_owned(),
                username: friend.handle(),
                initials: initials(friend.display_name()),
                avatar: friend.avatar_url(AVATAR_SIZE),
                status: cache
                    .presence(friend.id)
                    .map_or(Status::Offline, |presence| presence.status),
            })
            .collect(),
        connections: details
            .iter()
            .flat_map(|details| &details.connected_accounts)
            .map(|account| (account.service.clone(), account.name.clone()))
            .collect(),
    })
}

fn mutual_servers(
    cache: &Cache,
    details: Option<&Profile>,
    user: UserId,
    as_bot: bool,
) -> Vec<MutualServer> {
    let server = |id: GuildId, nickname: Option<&str>| {
        let guild = cache.guild(id)?;
        let name = guild.name.clone()?;
        Some(MutualServer {
            id,
            initials: initials(&name),
            name,
            icon: guild.icon_url(AVATAR_SIZE),
            nickname: nickname
                .filter(|nickname| !nickname.is_empty())
                .map(str::to_owned),
        })
    };
    if as_bot {
        return cache
            .guilds_with(user)
            .filter_map(|guild| server(guild.id, cache.nickname(guild.id, user)))
            .collect();
    }
    details
        .iter()
        .flat_map(|details| &details.mutual_guilds)
        .filter_map(|mutual| server(mutual.id, mutual.nick.as_deref()))
        .collect()
}

#[cfg(test)]
mod tests;
