use discidium_model::ThreadMember;
use serde::{Deserialize, Serialize};

use super::*;

const FRESH_FOR: Duration = Duration::from_mins(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) enum PostList {
    Forum(ChannelId),
    Guild(GuildId),
}

pub(crate) struct FoundPosts {
    pub threads: Vec<Channel>,
    pub members: Vec<ThreadMember>,
    pub latest: Vec<Message>,
    pub complete: bool,
}

struct Known {
    guild: GuildId,
    asked: Option<Instant>,
    loading: bool,
    opened: bool,
    failed: bool,
    loaded: bool,
    waiting: BTreeSet<ChannelId>,
    before: BTreeMap<ChannelId, Channel>,
    unconfirmed: BTreeMap<ChannelId, Channel>,
}

impl Known {
    const fn new(guild: GuildId) -> Self {
        Self {
            guild,
            asked: None,
            loading: false,
            opened: false,
            failed: false,
            loaded: false,
            waiting: BTreeSet::new(),
            before: BTreeMap::new(),
            unconfirmed: BTreeMap::new(),
        }
    }

    fn finish(&mut self) -> Vec<ChannelId> {
        self.loading = false;
        std::mem::take(&mut self.waiting).into_iter().collect()
    }
}

#[derive(Default)]
pub(super) struct Forums(BTreeMap<PostList, Known>);

#[derive(Serialize, Deserialize)]
pub(super) struct SavedForums(Vec<(PostList, GuildId)>);

impl SavedForums {
    pub(super) fn restore(self) -> Forums {
        let mut forums = Forums::default();
        for (list, guild) in self.0 {
            forums.0.insert(
                list,
                Known {
                    loaded: true,
                    ..Known::new(guild)
                },
            );
        }
        forums
    }
}

impl Forums {
    pub(super) fn saved(&self) -> SavedForums {
        SavedForums(
            self.0
                .iter()
                .filter(|(_, known)| known.loaded)
                .map(|(&list, known)| (list, known.guild))
                .collect(),
        )
    }

    pub(super) fn forget_server(&mut self, guild: GuildId) {
        self.0.retain(|_, known| known.guild != guild);
    }

    pub(super) fn forget(&mut self, forum: ChannelId) {
        self.0.remove(&PostList::Forum(forum));
    }

    fn asked_at(&mut self, list: PostList, asked: Instant) -> Option<&mut Known> {
        self.0
            .get_mut(&list)
            .filter(|known| known.loading && known.asked == Some(asked))
    }
}

struct KeptPost {
    list: PostList,
    post: Channel,
    joined: bool,
    author: Option<User>,
    member: Option<GuildMember>,
}

#[derive(Default)]
pub(super) struct KeptForums {
    lists: Vec<(PostList, Known)>,
    posts: Vec<KeptPost>,
}

impl KeptForums {
    pub(super) fn after_reconnect(mut self) -> Self {
        self.lists.retain(|(_, known)| known.loaded);
        for (_, known) in &mut self.lists {
            *known = Known {
                loaded: true,
                unconfirmed: std::mem::take(&mut known.unconfirmed),
                ..Known::new(known.guild)
            };
        }
        self
    }
}

fn activity(post: &Channel) -> u64 {
    post.last_message_id
        .map_or_else(|| post.id.get(), MessageId::get)
}

fn same_details(a: &Channel, b: &Channel) -> bool {
    let details = |post: &Channel| Channel {
        last_message_id: None,
        message_count: None,
        ..post.clone()
    };
    details(a) == details(b)
}

impl Cache {
    fn listed_posts(&self, list: PostList, guild: GuildId) -> impl Iterator<Item = &Channel> {
        self.guilds
            .get(&guild)
            .into_iter()
            .flat_map(|info| &info.channels)
            .filter_map(|id| self.channels.get(id))
            .filter(move |post| {
                let parent = post.parent_id.filter(|_| post.kind.is_thread());
                match list {
                    PostList::Forum(forum) => parent == Some(forum),
                    PostList::Guild(_) => parent
                        .and_then(|parent| self.channels.get(&parent))
                        .is_some_and(|parent| parent.kind.has_posts()),
                }
            })
    }

    pub fn forum_loaded(&self, forum: ChannelId) -> bool {
        self.forum_matches(forum, |known| known.loaded)
    }

    pub fn forum_failed(&self, forum: ChannelId) -> bool {
        self.forum_matches(forum, |known| known.opened && known.failed)
    }

    fn forum_matches(&self, forum: ChannelId, matches: impl Fn(&Known) -> bool) -> bool {
        let Some(guild) = self
            .channels
            .get(&forum)
            .filter(|channel| channel.kind.has_posts() && self.can_view(channel))
            .and_then(|channel| channel.guild_id)
        else {
            return false;
        };
        [PostList::Forum(forum), PostList::Guild(guild)]
            .into_iter()
            .filter_map(|list| self.forums.0.get(&list))
            .any(|known| known.guild == guild && matches(known))
    }

    pub(crate) fn start_posts(
        &mut self,
        list: PostList,
        guild: GuildId,
        forum: ChannelId,
        opening: bool,
        now: Instant,
    ) -> bool {
        let known = self
            .forums
            .0
            .entry(list)
            .or_insert_with(|| Known::new(guild));
        if known.loading {
            known.opened |= opening;
            known.waiting.insert(forum);
            return false;
        }
        let recent = known
            .asked
            .is_some_and(|asked| now.saturating_duration_since(asked) < FRESH_FOR);
        if recent && !(opening && known.failed) {
            return false;
        }
        let before = self
            .listed_posts(list, guild)
            .map(|post| (post.id, post.clone()))
            .collect();
        if let Some(known) = self.forums.0.get_mut(&list) {
            if known.failed && known.opened {
                self.activity_version = self.activity_version.wrapping_add(1);
            }
            known.failed = false;
            known.asked = Some(now);
            known.loading = true;
            known.opened = opening;
            known.waiting = BTreeSet::from([forum]);
            known.before = before;
        }
        true
    }

    pub(crate) fn finish_posts(
        &mut self,
        list: PostList,
        asked: Instant,
        found: FoundPosts,
    ) -> Vec<ChannelId> {
        let Some(known) = self.forums.asked_at(list, asked) else {
            return Vec::new();
        };
        known.loaded = true;
        let waiting = known.finish();
        let guild = known.guild;
        let before = std::mem::take(&mut known.before);
        let unconfirmed = std::mem::take(&mut known.unconfirmed);

        let reached = found.threads.last().map_or(0, activity);
        let listed: BTreeSet<ChannelId> = found.threads.iter().map(|post| post.id).collect();
        let threads: Vec<Channel> = found
            .threads
            .into_iter()
            .filter_map(|post| {
                let was = before.get(&post.id);
                self.settle_post(post, was)
            })
            .collect();
        self.add_threads(guild, &threads, &found.members);
        for latest in &found.latest {
            self.note_reply(latest);
        }

        let mut doubtful = BTreeMap::new();
        for (id, kept) in unconfirmed {
            if listed.contains(&id) || self.channels.get(&id) != Some(&kept) {
                continue;
            }
            if found.complete || activity(&kept) > reached {
                if let Some(post) = self.channels.get_mut(&id) {
                    post.thread_metadata.get_or_insert_default().archived = true;
                }
            } else {
                doubtful.insert(id, kept);
            }
        }
        if let Some(known) = self.forums.0.get_mut(&list) {
            known.unconfirmed = doubtful;
        }
        waiting
    }

    fn settle_post(&self, mut post: Channel, before: Option<&Channel>) -> Option<Channel> {
        let current = self.channels.get(&post.id);
        let untouched = match (current, before) {
            (Some(current), Some(before)) => same_details(current, before),
            (None, None) => true,
            (Some(_), None) | (None, Some(_)) => false,
        };
        if !untouched {
            return None;
        }
        if let Some(current) = current
            && current.last_message_id > post.last_message_id
        {
            post.last_message_id = current.last_message_id;
            post.message_count = current.message_count;
        }
        Some(post)
    }

    pub(crate) fn posts_failed(&mut self, list: PostList, asked: Instant) -> Vec<ChannelId> {
        let Some(known) = self.forums.asked_at(list, asked) else {
            return Vec::new();
        };
        known.failed = true;
        known.before.clear();
        let waiting = known.finish();
        if !known.opened {
            return Vec::new();
        }
        self.activity_version = self.activity_version.wrapping_add(1);
        waiting
    }

    pub(super) fn keep_forums(&mut self, guild: Option<GuildId>) -> KeptForums {
        let (taken, left) = std::mem::take(&mut self.forums.0)
            .into_iter()
            .partition(|(_, known)| guild.is_none_or(|guild| known.guild == guild));
        self.forums.0 = left;
        let lists: BTreeMap<PostList, Known> = taken;
        let posts = lists
            .iter()
            .filter(|(_, known)| known.loaded)
            .flat_map(|(list, known)| {
                self.listed_posts(*list, known.guild)
                    .filter(|post| !post.is_archived())
                    .map(|post| KeptPost {
                        list: *list,
                        joined: self.is_joined(post.id),
                        author: post
                            .owner_id
                            .and_then(|owner| self.users.get(&owner))
                            .cloned(),
                        member: post
                            .owner_id
                            .and_then(|owner| self.guild_members.get(&(known.guild, owner)))
                            .cloned(),
                        post: post.clone(),
                    })
            })
            .collect();
        KeptForums {
            lists: lists.into_iter().collect(),
            posts,
        }
    }

    pub(super) fn restore_forums(&mut self, kept: KeptForums) {
        for (list, mut known) in kept.lists {
            let present = match list {
                PostList::Forum(forum) => self
                    .channels
                    .get(&forum)
                    .is_some_and(|forum| forum.kind.has_posts() && self.can_view(forum)),
                PostList::Guild(guild) => self.guilds.contains_key(&guild),
            };
            if present {
                if !known.loading {
                    known.asked = None;
                }
                self.forums.0.insert(list, known);
            }
        }
        for kept in kept.posts {
            let id = kept.post.id;
            if self.channels.contains_key(&id) {
                if let Some(known) = self.forums.0.get_mut(&kept.list) {
                    known.unconfirmed.remove(&id);
                }
                continue;
            }
            let parent = kept
                .post
                .parent_id
                .and_then(|parent| self.channels.get(&parent));
            if kept.joined || !parent.is_some_and(|parent| self.can_view(parent)) {
                continue;
            }
            let Some(known) = self.forums.0.get_mut(&kept.list) else {
                continue;
            };
            known.unconfirmed.insert(id, kept.post.clone());
            if let Some(author) = kept.author {
                if let Some(member) = kept.member {
                    self.guild_members
                        .entry((known.guild, author.id))
                        .or_insert(member);
                }
                self.users.entry(author.id).or_insert(author);
            }
            self.insert_channel(kept.post);
        }
    }
}

#[cfg(test)]
mod tests;
