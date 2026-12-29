use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rune::LottieControl;
use rune::image::{Lottie, LottieCache};

use crate::state::Wake;

pub const FRAME: Duration = Duration::from_millis(33);

pub struct Animations {
    cache: LottieCache,
    loaded: HashMap<String, (Lottie, OnceCell<LottieControl>)>,
    playing: BTreeSet<String>,
    started: Instant,
}

impl Animations {
    pub fn new(wake: Wake) -> Self {
        Self {
            cache: LottieCache::new(Arc::new(move || wake())),
            loaded: HashMap::new(),
            playing: BTreeSet::new(),
            started: Instant::now(),
        }
    }

    pub fn load(&mut self, url: String, bytes: Arc<[u8]>) -> Lottie {
        let animation = self.cache.load(bytes);
        self.loaded
            .insert(url, (animation.clone(), OnceCell::new()));
        animation
    }

    pub fn get(&self, url: &str) -> Option<&LottieControl> {
        let (animation, control) = self.loaded.get(url)?;
        if let Some(control) = control.get() {
            return Some(control);
        }
        let ready = animation.control()?;
        ready.set_looping(true);
        Some(control.get_or_init(|| ready))
    }

    pub fn play(&mut self, url: &str, on: bool) {
        if on {
            self.playing.insert(url.to_owned());
        } else {
            self.playing.remove(url);
        }
    }

    pub fn step(&self) -> bool {
        let now = self.started.elapsed().as_secs_f64();
        let mut moving = false;
        for control in self.playing.iter().filter_map(|url| self.get(url)) {
            control.step(now, false, true);
            moving = true;
        }
        moving
    }
}

#[cfg(test)]
mod tests;
