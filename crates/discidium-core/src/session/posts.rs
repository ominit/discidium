use discidium_http::{NewPost, Upload};
use discidium_model::{Channel, ForumTag, Id, ThreadMember};

use super::outgoing::{read_files, store};
use super::servers::next_action;
use super::*;

#[derive(Clone, PartialEq, Eq)]
pub struct PostDraft {
    pub title: String,
    pub tags: Vec<Id<ForumTag>>,
    pub content: String,
    pub files: Vec<OutgoingFile>,
}

impl Shared {
    async fn create_post(
        &self,
        id: ActionId,
        channel: ChannelId,
        draft: PostDraft,
    ) -> Result<Channel, Error> {
        let mut files: Vec<Upload> = read_files(draft.files)
            .await
            .map_err(|(name, error)| Error::UnreadableFile { name, error })?;
        let attachments = match self.kind {
            AccountKind::User => store(self, channel, std::mem::take(&mut files)).await?,
            AccountKind::Bot => Vec::new(),
        };
        let post = Box::new(NewPost {
            title: draft.title,
            tags: draft.tags,
            message: CreateMessage {
                mobile_network_type: None,
                content: draft.content,
                nonce: None,
                tts: false,
                flags: 0,
                message_reference: None,
                allowed_mentions: None,
                attachments,
                sticker_ids: Vec::new(),
                poll: None,
            },
        });
        let endpoint = Endpoint::CreatePost {
            channel,
            post,
            files,
        };
        Ok(self
            .request_checked(id, "post this", endpoint)
            .await?
            .json()?)
    }
}

impl Session {
    pub fn create_post(&self, forum: ChannelId, draft: PostDraft) -> ActionId {
        let id = next_action();
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            let result = shared
                .create_post(id, forum, draft)
                .await
                .map(|post| {
                    let mut cache = shared.cache_mut();
                    let member = ThreadMember {
                        id: Some(post.id),
                        user_id: cache.me().map(|me| me.id),
                    };
                    if let Some(guild) = post.guild_id {
                        cache.add_threads(guild, std::slice::from_ref(&post), &[member]);
                    }
                    drop(cache);
                    shared.publish(&ClientEvent::ChannelOpened { channel: post.id });
                })
                .map_err(|error| error.to_string());
            shared.publish(&ClientEvent::Server(ServerEvent::Finished {
                id,
                action: "post this",
                result,
            }));
        });
        id
    }
}

#[cfg(test)]
mod tests;
