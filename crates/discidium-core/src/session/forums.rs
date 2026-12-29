use discidium_model::{Channel, Permissions, ThreadMember, lenient};

use super::*;
use crate::cache::{FoundPosts, PostList};

#[derive(Deserialize)]
struct Posts {
    #[serde(deserialize_with = "lenient::vec")]
    threads: Vec<Channel>,
    #[serde(default, deserialize_with = "lenient::vec")]
    members: Vec<ThreadMember>,
    #[serde(default, deserialize_with = "lenient::vec")]
    most_recent_messages: Vec<Message>,
    #[serde(default)]
    has_more: Option<bool>,
}

impl Shared {
    async fn find_posts(&self, list: PostList) -> Result<FoundPosts, Error> {
        let endpoint = match list {
            PostList::Forum(channel) => Endpoint::ForumPosts { channel },
            PostList::Guild(guild) => Endpoint::ActiveThreads { guild },
        };
        let posts: Posts = self.request(endpoint).await?.json()?;
        Ok(FoundPosts {
            threads: posts.threads,
            members: posts.members,
            latest: posts.most_recent_messages,
            complete: match list {
                PostList::Forum(_) => posts.has_more == Some(false),
                PostList::Guild(_) => true,
            },
        })
    }
}

impl Session {
    pub fn load_forum(&self, forum: ChannelId) {
        self.fetch_posts(forum, true);
    }

    pub fn prefetch_forum(&self, forum: ChannelId) {
        let connected = self
            .shared
            .audience
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .connection
            == ConnectionState::Connected;
        let cache = self.cache();
        let readable = cache.required_action().is_none()
            && cache.channel(forum).is_some_and(|channel| {
                let allowed = cache.permissions(channel);
                channel.kind.has_posts()
                    && allowed.contains(Permissions::VIEW_CHANNEL)
                    && allowed.contains(Permissions::READ_MESSAGE_HISTORY)
            });
        drop(cache);
        if connected && readable {
            self.fetch_posts(forum, false);
        }
    }

    fn fetch_posts(&self, forum: ChannelId, opening: bool) {
        let Some(guild) = self
            .cache()
            .channel(forum)
            .and_then(|channel| channel.guild_id)
        else {
            return;
        };
        let list = if self.capabilities().search {
            PostList::Forum(forum)
        } else {
            PostList::Guild(guild)
        };
        let asked = Instant::now();
        let wanted = self
            .shared
            .cache_mut()
            .start_posts(list, guild, forum, opening, asked);
        if !wanted {
            return;
        }
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            let loaded = match shared.find_posts(list).await {
                Ok(found) => shared.cache_mut().finish_posts(list, asked, found),
                Err(error) => {
                    debug!(%error, %forum, "forum posts not loaded");
                    let opened = shared.cache_mut().posts_failed(list, asked);
                    if !opened.is_empty() {
                        shared.publish(&ClientEvent::RequestFailed {
                            action: "load the forum posts".to_owned(),
                            error: error.to_string(),
                        });
                    }
                    opened
                }
            };
            for channel in loaded {
                shared.publish(&ClientEvent::ForumLoaded { channel });
            }
        });
    }
}

#[cfg(test)]
mod tests;
