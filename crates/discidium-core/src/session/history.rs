use super::*;

#[derive(Clone, Copy)]
enum Page {
    Preview,
    Open,
    Older,
    Around(MessageId),
}

impl Session {
    pub fn load_around(&self, channel: ChannelId, around: MessageId) {
        self.load_page(channel, Page::Around(around));
    }

    pub fn history_loading(&self, channel: ChannelId) -> bool {
        self.cache().loading_history.contains_key(&channel)
    }

    pub fn prefetch_history(&self, channel: ChannelId) -> bool {
        self.load_page(channel, Page::Preview)
    }

    pub fn open_history(&self, channel: ChannelId) {
        self.load_page(channel, Page::Open);
    }

    pub fn load_history(&self, channel: ChannelId) {
        self.load_page(channel, Page::Older);
    }

    fn load_page(&self, channel: ChannelId, page: Page) -> bool {
        let mut cache = self.shared.cache_mut();
        let preview = matches!(page, Page::Preview);
        if preview {
            if !cache.can_preview(channel) {
                return false;
            }
        } else {
            cache.visit_chat(channel);
        }
        if (preview && !cache.loading_history.is_empty())
            || cache.loading_history.contains_key(&channel)
        {
            return false;
        }
        let endpoint = match page {
            Page::Around(around) => Endpoint::GetMessagesAround {
                channel,
                around,
                limit: HISTORY_PAGE,
            },
            Page::Older | Page::Preview | Page::Open => {
                let history = cache.messages(channel).filter(|m| m.history_loaded);
                if history.is_some_and(|m| m.reached_start || !matches!(page, Page::Older)) {
                    return false;
                }
                Endpoint::GetMessages {
                    channel,
                    before: history.and_then(crate::Messages::oldest_sent),
                    limit: HISTORY_PAGE,
                }
            }
        };
        let asked = Instant::now();
        cache.loading_history.insert(channel, asked);
        if preview {
            cache.begin_preview(channel);
        }
        drop(cache);
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            let loaded = match shared.request(endpoint).await {
                Ok(response) => serde_json::from_str::<Vec<serde_json::Value>>(&response.body)
                    .map(|items| {
                        items
                            .into_iter()
                            .filter_map(|item| serde_json::from_value::<Message>(item).ok())
                            .collect::<Vec<_>>()
                    })
                    .map_err(|error| Error::Http(discidium_http::Error::Decode(error))),
                Err(error) => Err(error),
            };
            let mut cache = shared.cache_mut();
            if cache.loading_history.get(&channel) != Some(&asked) {
                return;
            }
            cache.loading_history.remove(&channel);
            match loaded {
                Ok(messages) => {
                    let reached_start = messages.len() < usize::from(HISTORY_PAGE);
                    if matches!(page, Page::Preview) {
                        if !cache.can_preview(channel) {
                            cache.take_preview(channel);
                            return;
                        }
                        cache.remember_preview(channel, &messages);
                    }
                    if matches!(page, Page::Around(_)) {
                        cache.show_around(channel, messages);
                    } else {
                        cache.merge_history(channel, messages, reached_start);
                    }
                    drop(cache);
                    shared.publish(&ClientEvent::HistoryLoaded { channel });
                }
                Err(error) => {
                    let unused = cache.take_preview(channel);
                    if matches!(
                        error,
                        Error::Http(discidium_http::Error::Api {
                            status: 403 | 404,
                            ..
                        })
                    ) {
                        cache.forget_stale(channel);
                    }
                    drop(cache);
                    if unused {
                        return;
                    }
                    shared.publish(&ClientEvent::HistoryFailed {
                        channel,
                        error: error.to_string(),
                    });
                }
            }
        });
        true
    }
}

#[cfg(test)]
mod tests;
