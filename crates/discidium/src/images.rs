use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use discidium_core::model::{Application, Id};
use discidium_core::net::Transport;
use rune::Pixels;
use rune::image::{Image, ImageCache, ImageLimits};
use tokio::runtime::Handle;
use tokio::sync::{Semaphore, mpsc, watch};

use crate::state::{Inbox, Wake};

mod disk;
mod games;
mod lottie;
mod retry;
mod tint;
pub use lottie::{Animations, FRAME};
pub use tint::darkened;

const PARALLEL_FETCHES: usize = 6;
pub const AVATAR_PT: f32 = 48.0;
pub const EMOJI_PT: f32 = 48.0;
const SCALE: f32 = 2.0;
const STREAM_OVER: u64 = 1 << 20;

pub struct Images {
    fetch: Fetch,
    disk: disk::Disk,
    replies: mpsc::UnboundedReceiver<Reply>,
    cache: ImageCache,
    images: HashMap<String, Image>,
    revision: u64,
    game_icons: HashMap<Id<Application>, Option<String>>,
    failed_art: HashSet<String>,
    decoding_art: Vec<Image>,
    requested: HashMap<String, f32>,
    retries: retry::Retries,
    faces: HashMap<String, Option<Pixels>>,
    tints: HashMap<String, rune::Color>,
    pub animations: Animations,
}

struct Reply {
    message: Inbox,
    cached: bool,
}

struct Fetch {
    transport: Option<Transport>,
    runtime: Handle,
    inbox: mpsc::UnboundedSender<Reply>,
    wake: Wake,
    online: watch::Sender<bool>,
    limit: Arc<Semaphore>,
    stand_in: Option<String>,
}

impl Images {
    pub fn new(
        runtime: Handle,
        wake: Wake,
        transport: Option<Transport>,
        stand_in: Option<String>,
    ) -> Self {
        let disk = disk::Disk::default();
        let decoded = disk.waker(Arc::clone(&wake));
        let animations = Animations::new(Arc::clone(&decoded));
        let (inbox, replies) = mpsc::unbounded_channel();
        let fetch = Fetch {
            transport,
            runtime,
            inbox,
            wake,
            online: watch::channel(true).0,
            limit: Arc::new(Semaphore::new(PARALLEL_FETCHES)),
            stand_in,
        };
        Self {
            fetch,
            disk,
            replies,
            cache: ImageCache::new(decoded),
            images: HashMap::new(),
            revision: 0,
            game_icons: HashMap::new(),
            failed_art: HashSet::new(),
            decoding_art: Vec::new(),
            requested: HashMap::new(),
            retries: retry::Retries::new(),
            faces: HashMap::new(),
            tints: HashMap::new(),
            animations,
        }
    }

    pub fn set_online(&mut self, online: bool) {
        self.fetch.online.send_replace(online);
    }

    pub fn set_cache(&mut self, folder: Option<PathBuf>) {
        if self.disk.folder() == folder.as_deref() {
            return;
        }
        self.disk.select(folder);
        let online = *self.fetch.online.borrow();
        self.fetch.online = watch::channel(online).0;
        (self.fetch.inbox, self.replies) = mpsc::unbounded_channel();
        self.images.clear();
        self.revision = self.revision.wrapping_add(1);
        self.game_icons.clear();
        self.failed_art.clear();
        self.decoding_art.clear();
        self.requested.clear();
        self.retries = retry::Retries::new();
        self.faces.clear();
        self.tints.clear();
        self.animations = Animations::new(self.disk.waker(Arc::clone(&self.fetch.wake)));
    }

    pub fn forget_cache(&mut self, folder: &Path) {
        if self.disk.folder() == Some(folder) {
            self.set_cache(None);
        }
        self.disk.forget(folder);
    }

    pub fn finish_cache(&self) {
        self.disk.finish();
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }

    pub fn get(&self, url: &str) -> Option<&Image> {
        self.images.get(url)
    }

    pub fn is_loaded(&self, url: &str) -> bool {
        self.images.contains_key(url) || self.animations.get(url).is_some()
    }

    pub fn face(&self, url: &str) -> Option<&Pixels> {
        self.faces.get(url)?.as_ref()
    }

    pub fn want_face(&mut self, url: &str) {
        if !self.faces.contains_key(url) {
            self.faces.insert(url.to_owned(), None);
        }
    }

    pub fn cut_faces(&mut self) -> bool {
        let mut cut = false;
        for (url, face) in self.faces.iter_mut().filter(|(_, face)| face.is_none()) {
            let decoded = self.images.get(url).and_then(Image::to_rgba);
            if let Some((width, height, rgba)) = decoded {
                *face = Some(Pixels::from_rgba(width, height, round(width, height, rgba)));
                cut = true;
            }
        }
        cut
    }

    pub fn request(&mut self, url: &str, size_pt: f32) {
        self.download(url, size_pt, false);
    }

    pub fn request_art(&mut self, url: &str) {
        self.download(url, 64.0, true);
    }

    fn download(&mut self, url: &str, size_pt: f32, artwork: bool) {
        let fetch = &self.fetch;
        if self.requested.contains_key(url) {
            return;
        }
        let read = self.disk.read(url);
        if read.is_none() && fetch.transport.is_none() {
            return;
        }
        self.requested.insert(url.to_owned(), size_pt);
        let address = fetch.stand_in.as_ref().map_or_else(
            || url.to_owned(),
            |stand_in| format!("{stand_in}/{}", url.trim_start_matches("https://")),
        );
        let url = url.to_owned();
        let transport = fetch.transport.clone();
        let inbox = fetch.inbox.clone();
        let wake = Arc::clone(&fetch.wake);
        let limit = Arc::clone(&fetch.limit);
        let failures = self.retries.sender.clone();
        let mut online = fetch.online.subscribe();
        fetch.runtime.spawn(async move {
            let bytes = if let Some(read) = read {
                read.await.ok().flatten()
            } else {
                None
            };
            let cached = bytes.is_some();
            let bytes = if let Some(bytes) = bytes {
                Some(bytes)
            } else if let Some(transport) = transport {
                let Ok(_permit) = limit.acquire().await else {
                    return;
                };
                if online.wait_for(|ready| *ready).await.is_err() || inbox.is_closed() {
                    return;
                }
                let result = tokio::select! {
                    () = inbox.closed() => return,
                    result = retry::download(&transport, &address, std::time::Duration::from_secs(15)) => result,
                };
                match result {
                    Ok(bytes) => Some(bytes),
                    Err(_) if artwork => None,
                    Err(failure) => {
                        if failures.send((url, failure)).is_ok() {
                            wake();
                        }
                        return;
                    }
                }
            } else {
                return;
            };
            let message = if artwork {
                Inbox::Artwork { url, bytes }
            } else if let Some(bytes) = bytes {
                Inbox::Avatar { url, bytes }
            } else {
                return;
            };
            if inbox.send(Reply { message, cached }).is_ok() {
                wake();
            }
        });
    }

    fn receive(&mut self) -> bool {
        let mut changed = false;
        while let Ok(Reply { message, cached }) = self.replies.try_recv() {
            changed = true;
            if let Inbox::Avatar { url, bytes } = message {
                self.show(url, bytes, !cached, false);
            } else if let Inbox::Artwork { url, bytes } = message {
                if let Some(bytes) = bytes {
                    self.show(url, bytes, !cached, true);
                } else {
                    self.failed_art.insert(url);
                }
            } else if let Inbox::GameIcon { application, url } = message {
                self.game_icon_loaded(application, url);
            }
        }
        changed
    }

    pub fn is_expected(&self, key: &str) -> bool {
        self.requested.contains_key(key)
    }

    pub fn expect(&mut self, key: &str, size_pt: f32) {
        self.requested.insert(key.to_owned(), size_pt);
    }

    pub fn loaded(&mut self, url: String, bytes: Vec<u8>) {
        self.show(url, bytes, false, false);
    }

    fn show(&mut self, url: String, bytes: Vec<u8>, save: bool, artwork: bool) {
        self.retries.succeeded(&url);
        let size_pt = self.requested.get(&url).copied().unwrap_or(AVATAR_PT);
        let path = url.split('?').next().unwrap_or_default();
        let bytes = Arc::<[u8]>::from(bytes);
        if path.ends_with(".json") {
            let animation = self.animations.load(url.clone(), Arc::clone(&bytes));
            if save {
                self.disk
                    .write(&url, bytes, disk::Decode::Sticker(animation));
            }
            return;
        }
        let limits = ImageLimits::new().with_stream_animations_over(STREAM_OVER);
        let image = self
            .cache
            .load_scaled_with_limits(Arc::clone(&bytes), size_pt, SCALE, limits);
        if save {
            self.disk
                .write(&url, bytes, disk::Decode::Picture(image.clone()));
        }
        if artwork {
            self.decoding_art.push(image.clone());
        }
        self.images.insert(url, image);
        self.revision = self.revision.wrapping_add(1);
    }
}

fn round(width: u32, height: u32, mut rgba: Vec<u8>) -> Vec<u8> {
    let (width, height) = (i64::from(width), i64::from(height));
    let radius = 4 * width.min(height);
    let inside = |x: i64, y: i64| {
        let (across, down) = (x - 4 * width, y - 4 * height);
        across * across + down * down <= radius * radius
    };
    let places = (0..height).flat_map(|y| (0..width).map(move |x| (8 * x, 8 * y)));
    for ([_, _, _, alpha], (x, y)) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(places) {
        let samples = [1, 3, 5, 7]
            .into_iter()
            .flat_map(|across| [1, 3, 5, 7].map(|down| (x + across, y + down)));
        let covered = samples.filter(|&(x, y)| inside(x, y)).count();
        *alpha = u8::try_from(usize::from(*alpha) * covered / 16).unwrap_or(u8::MAX);
    }
    rgba
}

#[cfg(test)]
mod tests;
