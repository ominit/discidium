use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use discidium_core::voice::{Encoded, Turn};
use discidium_core::{CallVideo, Feed, Session};
use discidium_video::{Matrix, Picture, Player};
use rune::NativeSurface;
use rune::native_surface::{self, ByteFrame, ColorInfo, Format, Orient};
use tracing::warn;

use crate::state::Wake;

struct Screen {
    player: Player,
    surface: NativeSurface,
    lit: Arc<AtomicBool>,
}

#[derive(Default)]
pub struct Wall {
    screens: Mutex<BTreeMap<Feed, Screen>>,
    news: Arc<AtomicU64>,
}

const fn orient(turn: Turn) -> Orient {
    match turn {
        Turn::Upright => Orient::UP,
        Turn::Right => Orient::ROTATE_90_CW,
        Turn::Half => Orient::ROTATE_180,
        Turn::Left => Orient::ROTATE_270_CW,
    }
}

fn hang(surface: &NativeSurface, picture: Picture, number: u64) {
    let frame = ByteFrame {
        width: picture.width,
        height: picture.height,
        format: if picture.full_range {
            Format::Nv12Full
        } else {
            Format::Nv12Video
        },
        color: ColorInfo {
            matrix: match picture.matrix {
                Matrix::Bt601 => native_surface::Matrix::Bt601,
                Matrix::Bt709 => native_surface::Matrix::Bt709,
            },
            ..ColorInfo::default()
        },
        planes: picture.planes,
    };
    if let Err(error) = surface.push_bytes_oriented(frame, number, orient(picture.turn)) {
        warn!(error, "could not show a video frame");
    }
}

impl Wall {
    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<Feed, Screen>> {
        self.screens.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn arrange(&self, wanted: &BTreeSet<Feed>, session: Option<&Session>, wake: &Wake) {
        let mut screens = self.lock();
        let gone: Vec<Screen> = screens
            .extract_if(.., |feed, _| !wanted.contains(feed))
            .map(|(_, screen)| screen)
            .collect();
        if let Some(session) = session {
            for feed in wanted {
                if screens.contains_key(feed) {
                    continue;
                }
                match self.open(*feed, session, wake) {
                    Ok(screen) => {
                        screens.insert(*feed, screen);
                    }
                    Err(error) => warn!(%error, "could not start a video decoder"),
                }
            }
        }
        drop(screens);
        if !gone.is_empty() {
            self.news.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn open(&self, feed: Feed, session: &Session, wake: &Wake) -> std::io::Result<Screen> {
        let surface = NativeSurface::new();
        surface.set_waker(Arc::clone(wake));
        let lit = Arc::<AtomicBool>::default();
        let (canvas, light, news) = (surface.clone(), Arc::clone(&lit), Arc::clone(&self.news));
        let mut number = 0;
        let mut dimensions = None;
        let wake = Arc::clone(wake);
        let player = Player::start(
            move |picture| {
                let size = (picture.width, picture.height, picture.turn);
                number += 1;
                hang(&canvas, picture, number);
                if dimensions.replace(size) != Some(size) {
                    light.store(true, Ordering::Relaxed);
                    news.fetch_add(1, Ordering::Relaxed);
                    wake();
                }
            },
            session.feed_refresher(feed),
        )?;
        Ok(Screen {
            player,
            surface,
            lit,
        })
    }

    pub fn picture(&self, feed: Feed) -> Option<NativeSurface> {
        self.lock()
            .get(&feed)
            .filter(|screen| screen.lit.load(Ordering::Relaxed))
            .map(|screen| screen.surface.clone())
    }

    pub fn news(&self) -> u64 {
        self.news.load(Ordering::Relaxed)
    }
}

impl CallVideo for Wall {
    fn see(&self, feed: Feed, frame: Encoded) {
        if let Some(screen) = self.lock().get(&feed) {
            screen.player.push(frame);
        }
    }
}
