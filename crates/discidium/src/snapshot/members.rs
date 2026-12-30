use std::collections::BTreeMap;

use discidium_core::model::ListItem;

use super::*;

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
        platforms: Platforms,
        avatar: Option<String>,
        color: Option<u32>,
        tag: Option<ServerTag>,
        activity: Option<StatusLine>,
        owner: bool,
        bot: bool,
    },
}

impl MemberRow {
    pub fn key(&self) -> String {
        match self {
            Self::Note(_) => "member-note".to_owned(),
            Self::Group { key, .. } => key.clone(),
            Self::Member { id, .. } => format!("member-{id}"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemberRows {
    count: usize,
    loaded: BTreeMap<usize, MemberRow>,
    version: u64,
}

impl MemberRows {
    pub const fn count(&self) -> usize {
        self.count
    }

    pub fn get(&self, index: usize) -> Option<&MemberRow> {
        self.loaded.get(&index)
    }

    pub const fn version(&self) -> u64 {
        self.version
    }
}

const MEMBERS_HIDDEN: &str = "This bot can't see who's in the server. Turn on Server Members Intent for it in the Discord developer portal, then log in again.";

pub(super) fn member_rows(cache: &Cache, guild: GuildId) -> MemberRows {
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
    let row = |item: &ListItem| match item {
        ListItem::Group(group) => {
            let role = roles.iter().find(|role| role.id.to_string() == group.id);
            let name = match group.id.as_str() {
                "online" => "Online".to_owned(),
                "offline" => "Offline".to_owned(),
                _ => role.map_or_else(|| "Members".to_owned(), |role| role.name.clone()),
            };
            MemberRow::Group {
                color: role.map(|role| role.color).filter(|color| *color != 0),
                key: format!("group-{}", group.id),
                label: format!("{name} — {}", group.count),
            }
        }
        ListItem::Member(member) => {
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
                platforms: platforms(cache, member.user.id),
                avatar: member.user.avatar_url(AVATAR_SIZE),
                tag: member.user.server_tag(),
                activity: activity_line(cache, member.user.id),
                owner: owner == Some(member.user.id),
                bot: member.user.bot,
            }
        }
    };
    let note = access
        .filter(|access| !access.members)
        .map(|_| MemberRow::Note(MEMBERS_HIDDEN));
    let items = cache.member_rows(guild);
    if items.is_empty() && note.is_none() {
        return MemberRows::default();
    }
    let first = usize::from(note.is_some());
    let mut hasher = DefaultHasher::new();
    MemberRows {
        count: first + items.len(),
        loaded: note
            .into_iter()
            .enumerate()
            .chain(
                items
                    .iter()
                    .enumerate()
                    .filter_map(|(index, item)| Some((first + index, row(item.as_ref()?)))),
            )
            .inspect(|(index, row)| {
                (index, std::mem::discriminant(row)).hash(&mut hasher);
                match row {
                    MemberRow::Note(_) => {}
                    MemberRow::Group { key, .. } => key.hash(&mut hasher),
                    MemberRow::Member { id, .. } => id.hash(&mut hasher),
                }
            })
            .collect(),
        version: hasher.finish(),
    }
}

#[cfg(test)]
mod tests;
