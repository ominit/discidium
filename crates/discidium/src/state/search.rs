use discidium_core::SearchScope;
use discidium_core::model::Message;

use super::*;
use crate::clock::Moment;
use crate::format::parse_timestamp_ms;
use crate::markdown;
use crate::snapshot::CacheNames;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub id: MessageId,
    pub channel: ChannelId,
    pub place: String,
    pub author: String,
    pub author_color: Option<u32>,
    pub time: Moment,
    pub content: Rendered,
    sent_ms: u64,
    timed_source: Option<(Option<GuildId>, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchResults {
    Loading,
    Found { total: u32, hits: Vec<SearchHit> },
    Failed(String),
}

impl SearchResults {
    pub fn hits(&self) -> &[SearchHit] {
        match self {
            Self::Found { hits, .. } => hits,
            Self::Loading | Self::Failed(_) => &[],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Search {
    pub scope: SearchScope,
    pub query: String,
    pub results: SearchResults,
}

fn render(cache: &Cache, guild: Option<GuildId>, source: &str, today: &Today) -> Rendered {
    let lookup = CacheNames::new(cache, guild).with_times(today);
    markdown::render_with(source, &lookup.names())
}

fn hit(cache: &Cache, message: &Message, today: &Today) -> SearchHit {
    let guild = message.guild_id.or_else(|| {
        cache
            .channel(message.channel_id)
            .and_then(|channel| channel.guild_id)
    });
    let author = guild
        .and_then(|guild| cache.nickname(guild, message.author.id))
        .map_or_else(
            || {
                cache
                    .user(message.author.id)
                    .unwrap_or(&message.author)
                    .display_name()
                    .to_owned()
            },
            str::to_owned,
        );
    let sent = parse_timestamp_ms(&message.timestamp).unwrap_or_else(|| message.id.timestamp_ms());
    let content = render(cache, guild, &message.content, today);
    SearchHit {
        id: message.id,
        channel: message.channel_id,
        place: cache
            .channel(message.channel_id)
            .map(|channel| {
                if channel.kind.is_private() {
                    cache.channel_label(channel)
                } else {
                    format!("#{}", cache.channel_label(channel))
                }
            })
            .unwrap_or_default(),
        author,
        author_color: guild.and_then(|guild| cache.role_color(guild, message.author.id)),
        time: today.moment(sent),
        sent_ms: sent,
        timed_source: (!content.times.is_empty()).then(|| (guild, message.content.clone())),
        content,
    }
}

impl ClientScreen {
    pub(super) fn search_scope(&self) -> Option<SearchScope> {
        match self.place {
            Place::Guild(guild) => Some(SearchScope::Guild(guild)),
            Place::Home => self.channel.map(SearchScope::Channel),
        }
    }

    pub(super) fn refresh_search(&mut self) {
        let today = self.today();
        let Some(Search {
            results: SearchResults::Found { hits, .. },
            ..
        }) = &mut self.search
        else {
            return;
        };
        for hit in hits {
            hit.time = today.moment(hit.sent_ms);
            if let Some((guild, source)) = &hit.timed_source {
                hit.content = render(&self.session.cache(), *guild, source, &today);
            }
        }
    }

    pub(super) fn receive_search(&mut self, event: &ClientEvent) {
        let today = self.today();
        let Some(search) = self.search.as_mut() else {
            return;
        };
        match event {
            ClientEvent::SearchResults {
                scope,
                query,
                total,
                messages,
            } if *query == search.query && *scope == search.scope => {
                let cache = self.session.cache();
                let hits = messages
                    .iter()
                    .map(|message| hit(&cache, message, &today))
                    .collect();
                drop(cache);
                search.results = SearchResults::Found {
                    total: *total,
                    hits,
                };
            }
            ClientEvent::SearchFailed {
                scope,
                query,
                error,
            } if *query == search.query && *scope == search.scope => {
                search.results = SearchResults::Failed(error.clone());
            }
            ClientEvent::Gateway(_)
            | ClientEvent::Connection(_)
            | ClientEvent::HistoryLoaded { .. }
            | ClientEvent::HistoryFailed { .. }
            | ClientEvent::MessageSent { .. }
            | ClientEvent::SendFailed { .. }
            | ClientEvent::RequestFailed { .. }
            | ClientEvent::ChannelOpened { .. }
            | ClientEvent::PinsLoaded { .. }
            | ClientEvent::CommandsLoaded { .. }
            | ClientEvent::FormOpened(_)
            | ClientEvent::ProfileLoaded { .. }
            | ClientEvent::PersonMessaged { .. }
            | ClientEvent::ForumLoaded { .. }
            | ClientEvent::GifsLoaded { .. }
            | ClientEvent::FavoriteGifsChanged
            | ClientEvent::EmojiUsesChanged
            | ClientEvent::StickerPacksLoaded
            | ClientEvent::NoteLoaded { .. }
            | ClientEvent::ProfileSaved { .. }
            | ClientEvent::PollSent { .. }
            | ClientEvent::CallChanged
            | ClientEvent::Server(_)
            | ClientEvent::CallEnded(_)
            | ClientEvent::CallAnswer { .. }
            | ClientEvent::ConversationRestored { .. }
            | ClientEvent::ConversationsRestored
            | ClientEvent::ReactorsLoaded { .. }
            | ClientEvent::LatestReplyLoaded { .. }
            | ClientEvent::UploadFinished { .. }
            | ClientEvent::SearchResults { .. }
            | ClientEvent::SearchFailed { .. } => {}
        }
    }
}

impl State {
    pub fn search_field(&mut self) -> &mut TextEdit {
        match &mut self.screen {
            Screen::Client(client) => &mut client.search_field,
            Screen::Starting | Screen::Login(_) => &mut self.scratch,
        }
    }

    pub fn submit_search(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        let query = client.search_field.text.trim().to_owned();
        let Some(scope) = client.search_scope() else {
            return;
        };
        if query.is_empty() || !client.session.capabilities().search {
            return;
        }
        client.hide_profile();
        client.search = Some(Search {
            scope,
            query: query.clone(),
            results: SearchResults::Loading,
        });
        client.session.search(scope, query);
        client.refresh();
    }

    pub fn open_mentions(&mut self) {
        let Some(client) = self.client_mut() else {
            return;
        };
        if client
            .search
            .take_if(|search| search.scope == SearchScope::Mentions)
            .is_some()
        {
            return;
        }
        client.settings = None;
        client.hide_profile();
        client.search = Some(Search {
            scope: SearchScope::Mentions,
            query: String::new(),
            results: SearchResults::Loading,
        });
        client.session.search(SearchScope::Mentions, String::new());
        client.refresh();
    }

    pub fn close_search(&mut self) {
        if let Some(client) = self.client_mut() {
            client.search = None;
        }
    }

    pub fn open_search_hit(&mut self, channel: ChannelId, message: MessageId) {
        let search = self.client_mut().and_then(|client| client.search.take());
        self.open_link(channel, Some(message));
        if let Some(client) = self.client_mut() {
            client.search = search;
        }
    }
}
