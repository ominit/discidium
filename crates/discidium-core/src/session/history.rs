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
        self.cache().history_loading(channel)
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
        let previous = cache.channel(channel).and_then(|info| info.last_message_id);
        let Some(token) = cache.start_history(channel, preview) else {
            return false;
        };
        drop(cache);
        let shared = Arc::clone(&self.shared);
        self.runtime.spawn(async move {
            let loaded = match shared.request(endpoint).await {
                Ok(response) => parse_page(&response.body),
                Err(error) => Err(error),
            };
            let mut cache = shared.cache_mut();
            let Some(deleted) = cache.finish_history(channel, &token) else {
                return;
            };
            match loaded {
                Ok((mut messages, reached_start)) => {
                    messages.retain(|message| !deleted.contains(&message.id));
                    if matches!(page, Page::Preview) {
                        if !cache.can_preview(channel) {
                            let unused = cache.take_preview(channel);
                            cache.forget_stale(channel);
                            drop(cache);
                            if !unused {
                                shared.publish(&ClientEvent::HistoryFailed {
                                    channel,
                                    error: "You no longer have access to this channel.".to_owned(),
                                });
                            }
                            return;
                        }
                        cache.remember_preview(channel, &messages);
                    }
                    if matches!(page, Page::Around(_)) {
                        cache.show_around(channel, messages);
                    } else {
                        cache.merge_history(channel, messages, reached_start);
                        if let Some(last) =
                            cache.channel(channel).and_then(|info| info.last_message_id)
                            && Some(last) > previous
                            && !deleted.contains(&last)
                        {
                            cache.check_latest(channel, last);
                        }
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

fn parse_page(body: &str) -> Result<(Vec<Message>, bool), Error> {
    let rows: Vec<serde_json::Value> =
        serde_json::from_str(body).map_err(discidium_http::Error::Decode)?;
    let reached_start = rows.len() < usize::from(HISTORY_PAGE);
    let mut messages = Vec::with_capacity(rows.len());
    let mut failed = None;
    for row in rows {
        match serde_json::from_value(row) {
            Ok(message) => messages.push(message),
            Err(error) => failed = Some(error),
        }
    }
    if messages.is_empty()
        && let Some(error) = failed
    {
        return Err(discidium_http::Error::Decode(error).into());
    }
    Ok((messages, reached_start))
}

#[cfg(test)]
mod tests;
