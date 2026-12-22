use std::sync::{Arc, PoisonError};
use std::time::Duration;

use discidium_http::Endpoint;
use discidium_model::{ChannelId, MessageId, User};
use tracing::debug;

use super::{ClientEvent, Error, Session, Shared};
use crate::cache::ReactorQuery;

const PAUSE: Duration = Duration::from_millis(250);

#[derive(Default)]
pub(super) struct Queue {
    waiting: Vec<Asked>,
    running: bool,
}

struct Asked {
    channel: ChannelId,
    message: MessageId,
    query: ReactorQuery,
}

impl Session {
    pub fn load_reactors(&self, channel: ChannelId, message: MessageId) {
        let wanted = self.shared.cache_mut().ask_reactors(channel, message);
        if wanted.is_empty() {
            return;
        }
        let mut queue = self
            .shared
            .reactors
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (kept, dropped): (Vec<_>, Vec<_>) = std::mem::take(&mut queue.waiting)
            .into_iter()
            .partition(|asked| asked.channel == channel);
        queue.waiting = kept;
        queue
            .waiting
            .extend(wanted.into_iter().rev().map(|query| Asked {
                channel,
                message,
                query,
            }));
        let idle = !std::mem::replace(&mut queue.running, true);
        drop(queue);
        for asked in dropped {
            self.shared.cache_mut().unask_reactors(
                asked.channel,
                asked.message,
                &asked.query.emoji,
            );
        }
        if idle {
            self.runtime.spawn(work(Arc::clone(&self.shared)));
        }
    }
}

async fn work(shared: Arc<Shared>) {
    while let Some(asked) = next(&shared) {
        match load(&shared, &asked).await {
            Ok(users) => {
                shared.cache_mut().set_reactors(
                    asked.channel,
                    asked.message,
                    &asked.query.emoji,
                    users,
                );
                shared.publish(&ClientEvent::ReactorsLoaded {
                    message: asked.message,
                });
            }
            Err(error) => debug!(%error, "could not load who reacted"),
        }
    }
}

fn next(shared: &Shared) -> Option<Asked> {
    let mut queue = shared
        .reactors
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let asked = queue.waiting.pop();
    queue.running = asked.is_some();
    asked
}

async fn load(shared: &Shared, asked: &Asked) -> Result<Vec<User>, Error> {
    let mut users = Vec::new();
    for (wanted, burst) in [(asked.query.normal, false), (asked.query.burst, true)] {
        if !wanted {
            continue;
        }
        let response = shared
            .request(Endpoint::GetReactors {
                channel: asked.channel,
                message: asked.message,
                emoji: asked.query.emoji.route(),
                burst,
            })
            .await;
        tokio::time::sleep(PAUSE).await;
        users.extend(response?.json::<Vec<User>>()?);
    }
    Ok(users)
}
