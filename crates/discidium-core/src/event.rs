use std::sync::Arc;

use discidium_model::gateway::Event;
use discidium_model::{ChannelId, Message, MessageId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectionState {
    Connecting,
    Connected,
    Reconnecting { reason: String },
    Failed { reason: String },
}

#[derive(Clone, Debug)]
pub enum ClientEvent {
    Gateway(Arc<Event>),
    Connection(ConnectionState),
    HistoryLoaded {
        channel: ChannelId,
    },
    HistoryFailed {
        channel: ChannelId,
        error: String,
    },
    MessageSent {
        channel: ChannelId,
        nonce: MessageId,
        id: MessageId,
    },
    SendFailed {
        channel: ChannelId,
        nonce: MessageId,
        error: String,
    },
    RequestFailed {
        action: String,
        error: String,
    },
    ChannelOpened {
        channel: ChannelId,
    },
    CommandsLoaded {
        channel: ChannelId,
    },
    FormOpened(Arc<serde_json::Value>),
    ProfileLoaded {
        user: discidium_model::UserId,
    },
    PersonMessaged {
        user: discidium_model::UserId,
        content: String,
        failure: Option<crate::SendFailure>,
    },
    PinsLoaded {
        channel: ChannelId,
    },
    ForumLoaded {
        channel: ChannelId,
    },
    UploadFinished {
        channel: ChannelId,
    },
    Server(crate::ServerEvent),
    CallChanged,
    CallEnded(crate::CallEnd),
    CallAnswer {
        channel: ChannelId,
        answer: Result<bool, crate::CallRefusal>,
    },
    FavoriteGifsChanged,
    EmojiUsesChanged,
    StickerPacksLoaded,
    NoteLoaded {
        user: discidium_model::UserId,
    },
    ProfileSaved {
        problem: Option<String>,
    },
    PollSent {
        problem: Option<String>,
    },
    ConversationRestored {
        channel: ChannelId,
    },
    ConversationsRestored,
    LatestReplyLoaded {
        thread: ChannelId,
    },
    ReactorsLoaded {
        message: MessageId,
    },
    GifsLoaded {
        query: crate::GifQuery,
        results: Result<crate::GifResults, String>,
    },
    SearchResults {
        scope: crate::SearchScope,
        query: String,
        total: u32,
        messages: Vec<Message>,
    },
    SearchFailed {
        scope: crate::SearchScope,
        query: String,
        error: String,
    },
}
