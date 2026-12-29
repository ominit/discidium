use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::mpsc::Sender;

use discidium_core::model::{Application, Id};
use discidium_core::net::Transport;
use rune::Pixels;
use rune::image::{Image, ImageCache, ImageLimits};
use tokio::runtime::Handle;
use tokio::sync::Semaphore;
use tracing::debug;

use crate::state::{Inbox, Wake};

mod games;
mod lottie;
mod tint;
pub use lottie::{Animations, FRAME};
pub use tint::darkened;

const PARALLEL_FETCHES: usize = 6;
pub const AVATAR_PT: f32 = 48.0;
pub const EMOJI_PT: f32 = 48.0;
const SCALE: f32 = 2.0;
const STREAM_OVER: u64 = 1 << 20;

pub struct Images {
    fetch: Option<Fetch>,
    cache: ImageCache,
    images: HashMap<String, Image>,
    game_icons: HashMap<Id<Application>, Option<String>>,
    failed_art: HashSet<String>,
    decoding_art: Vec<Image>,
    requested: HashMap<String, f32>,
    faces: HashMap<String, Option<Pixels>>,
    tints: HashMap<String, rune::Color>,
    pub animations: Animations,
}

struct Fetch {
    transport: Transport,
    runtime: Handle,
    inbox: Sender<Inbox>,
    wake: Wake,
    limit: Arc<Semaphore>,
    stand_in: Option<String>,
}

impl Images {
    pub fn new(
        runtime: Handle,
        inbox: Sender<Inbox>,
        wake: Wake,
        transport: Option<Transport>,
        stand_in: Option<String>,
    ) -> Self {
        let redraw = Arc::clone(&wake);
        let animations = Animations::new(Arc::clone(&wake));
        let fetch = transport.map(|transport| Fetch {
            transport,
            runtime,
            inbox,
            wake,
            limit: Arc::new(Semaphore::new(PARALLEL_FETCHES)),
            stand_in,
        });
        Self {
            fetch,
            cache: ImageCache::new(Arc::new(move || redraw())),
            images: HashMap::new(),
            game_icons: HashMap::new(),
            failed_art: HashSet::new(),
            decoding_art: Vec::new(),
            requested: HashMap::new(),
            faces: HashMap::new(),
            tints: HashMap::new(),
            animations,
        }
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
        let Some(fetch) = &self.fetch else {
            return;
        };
        if self.requested.contains_key(url) {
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
        fetch.runtime.spawn(async move {
            let Ok(_permit) = limit.acquire().await else {
                return;
            };
            let result = transport
                .image(&address)
                .send()
                .await
                .and_then(|r| r.error_for_status());
            let bytes = match result {
                Ok(response) => response.bytes().await,
                Err(error) => Err(error),
            };
            let message = match bytes {
                Ok(bytes) if artwork => Inbox::Artwork {
                    url,
                    bytes: Some(bytes.to_vec()),
                },
                Ok(bytes) => Inbox::Avatar {
                    url,
                    bytes: bytes.to_vec(),
                },
                Err(error) => {
                    debug!(%error, "image download failed");
                    if !artwork {
                        return;
                    }
                    Inbox::Artwork { url, bytes: None }
                }
            };
            if inbox.send(message).is_ok() {
                wake();
            }
        });
    }

    pub fn is_expected(&self, key: &str) -> bool {
        self.requested.contains_key(key)
    }

    pub fn expect(&mut self, key: &str, size_pt: f32) {
        self.requested.insert(key.to_owned(), size_pt);
    }

    pub fn loaded(&mut self, url: String, bytes: Vec<u8>) {
        let size_pt = self.requested.get(&url).copied().unwrap_or(AVATAR_PT);
        let path = url.split('?').next().unwrap_or_default();
        if path.ends_with(".json") {
            self.animations.load(url, bytes);
            return;
        }
        let limits = ImageLimits::new().with_stream_animations_over(STREAM_OVER);
        let image = self
            .cache
            .load_scaled_with_limits(bytes, size_pt, SCALE, limits);
        self.images.insert(url, image);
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
