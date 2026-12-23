use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::Sender;

use discidium_core::net::Transport;
use rune::image::{Image, ImageCache, ImageLimits};
use tokio::runtime::Handle;
use tokio::sync::Semaphore;
use tracing::debug;

use crate::state::{Inbox, Wake};

const PARALLEL_FETCHES: usize = 6;
pub const AVATAR_PT: f32 = 48.0;
pub const EMOJI_PT: f32 = 48.0;
const SCALE: f32 = 2.0;
const STREAM_OVER: u64 = 1 << 20;

pub struct Images {
    fetch: Option<Fetch>,
    cache: ImageCache,
    images: HashMap<String, Image>,
    requested: HashMap<String, f32>,
}

struct Fetch {
    transport: Transport,
    runtime: Handle,
    inbox: Sender<Inbox>,
    wake: Wake,
    limit: Arc<Semaphore>,
}

impl Images {
    pub fn new(
        runtime: Handle,
        inbox: Sender<Inbox>,
        wake: Wake,
        transport: Option<Transport>,
    ) -> Self {
        let redraw = Arc::clone(&wake);
        let fetch = transport.map(|transport| Fetch {
            transport,
            runtime,
            inbox,
            wake,
            limit: Arc::new(Semaphore::new(PARALLEL_FETCHES)),
        });
        Self {
            fetch,
            cache: ImageCache::new(Arc::new(move || redraw())),
            images: HashMap::new(),
            requested: HashMap::new(),
        }
    }

    pub fn get(&self, url: &str) -> Option<&Image> {
        self.images.get(url)
    }

    pub fn request(&mut self, url: &str, size_pt: f32) {
        let Some(fetch) = &self.fetch else {
            return;
        };
        if self.requested.insert(url.to_owned(), size_pt).is_some() {
            return;
        }
        let url = url.to_owned();
        let transport = fetch.transport.clone();
        let inbox = fetch.inbox.clone();
        let wake = Arc::clone(&fetch.wake);
        let limit = Arc::clone(&fetch.limit);
        fetch.runtime.spawn(async move {
            let Ok(_permit) = limit.acquire().await else {
                return;
            };
            let bytes = match transport.image(&url).send().await {
                Ok(response) if response.status().is_success() => response.bytes().await,
                Ok(response) => {
                    debug!(status = %response.status(), %url, "avatar not found");
                    return;
                }
                Err(error) => Err(error),
            };
            match bytes {
                Ok(bytes) => {
                    if inbox
                        .send(Inbox::Avatar {
                            url,
                            bytes: bytes.to_vec(),
                        })
                        .is_ok()
                    {
                        wake();
                    }
                }
                Err(error) => debug!(%error, "avatar download failed"),
            }
        });
    }

    pub fn expect(&mut self, key: &str, size_pt: f32) {
        self.requested.insert(key.to_owned(), size_pt);
    }

    pub fn loaded(&mut self, url: String, bytes: Vec<u8>) {
        let size_pt = self.requested.get(&url).copied().unwrap_or(AVATAR_PT);
        let path = url.split('?').next().unwrap_or_default();
        let image = if path.ends_with(".gif") || path.contains("/stickers/") {
            let limits = ImageLimits::new().with_stream_animations_over(STREAM_OVER);
            self.cache
                .load_scaled_with_limits(bytes, size_pt, SCALE, limits)
        } else {
            self.cache.load_scaled(bytes, size_pt, SCALE)
        };
        self.images.insert(url, image);
    }
}
