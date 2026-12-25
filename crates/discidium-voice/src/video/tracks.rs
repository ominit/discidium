use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use discidium_model::UserId;

use super::assembly::{Assembly, Whole};
use super::{Camera, Packet};

const FULL: u8 = 100;
const HALF: u8 = 50;
const LEAST: u8 = 25;
const SAME_SIZE: std::ops::RangeInclusive<f64> = 0.8..=1.25;
const FULL_FROM: f64 = 640.0 * 480.0;
const HALF_FROM: f64 = 320.0 * 180.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layer {
    pub ssrc: u32,
    pub rtx: u32,
    pub quality: u8,
    pub active: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wants {
    pub quality: BTreeMap<u32, u8>,
    pub pixels: BTreeMap<u32, f64>,
}

struct Track {
    layers: Vec<Layer>,
    pixels: Option<f64>,
    showing: Option<u32>,
    assemblies: BTreeMap<u32, Assembly>,
}

#[derive(Default)]
pub struct Tracks {
    users: BTreeMap<UserId, Track>,
    shown: BTreeMap<UserId, f64>,
}

const fn quality_for(pixels: f64) -> u8 {
    if pixels >= FULL_FROM {
        FULL
    } else if pixels >= HALF_FROM {
        HALF
    } else {
        LEAST
    }
}

impl Track {
    fn wanted(&self) -> Option<(Layer, u8)> {
        let quality = quality_for(self.pixels?);
        let mut layers: Vec<Layer> = self.layers.iter().copied().filter(|l| l.active).collect();
        layers.sort_by_key(|layer| layer.quality);
        let layer = layers
            .iter()
            .find(|layer| layer.quality >= quality)
            .or(layers.last())?;
        Some((*layer, quality))
    }

    fn tidy(&mut self) {
        let wanted = self.wanted().map(|(layer, _)| layer.ssrc);
        if wanted.is_none() {
            self.showing = None;
        }
        let showing = self.showing;
        self.assemblies
            .retain(|ssrc, _| Some(*ssrc) == wanted || Some(*ssrc) == showing);
        if let Some(wanted) = wanted {
            self.assemblies.entry(wanted).or_default();
        }
    }
}

impl Tracks {
    pub fn update(&mut self, user: UserId, layers: Vec<Layer>) -> Vec<Layer> {
        let before = self
            .users
            .get(&user)
            .map(|track| track.layers.clone())
            .unwrap_or_default();
        let kept: BTreeSet<u32> = layers.iter().map(|layer| layer.ssrc).collect();
        if layers.is_empty() {
            self.users.remove(&user);
        } else {
            let pixels = self.shown.get(&user).copied();
            let track = self.users.entry(user).or_insert(Track {
                layers: Vec::new(),
                pixels,
                showing: None,
                assemblies: BTreeMap::new(),
            });
            track.layers = layers;
            track.showing = track.showing.filter(|ssrc| kept.contains(ssrc));
            track.tidy();
        }
        before
            .into_iter()
            .filter(|layer| !kept.contains(&layer.ssrc))
            .collect()
    }

    pub fn show(&mut self, mut shown: BTreeMap<UserId, f64>) {
        for (user, pixels) in &mut shown {
            if let Some(before) = self.shown.get(user)
                && SAME_SIZE.contains(&(*pixels / before))
            {
                *pixels = *before;
            }
        }
        for (user, track) in &mut self.users {
            track.pixels = shown.get(user).copied();
            track.tidy();
        }
        self.shown = shown;
    }

    pub fn take_shown(&mut self) -> BTreeMap<UserId, f64> {
        std::mem::take(&mut self.shown)
    }

    pub fn camera(&self, user: UserId) -> Camera {
        match self.users.get(&user) {
            None => Camera::Off,
            Some(track) if track.layers.iter().any(|layer| layer.active) => Camera::On,
            Some(_) => Camera::Paused,
        }
    }

    pub fn wants(&self) -> Wants {
        let mut wants = Wants::default();
        for track in self.users.values() {
            wants
                .quality
                .extend(track.layers.iter().map(|layer| (layer.ssrc, 0)));
            if let (Some((layer, quality)), Some(pixels)) = (track.wanted(), track.pixels) {
                wants.quality.insert(layer.ssrc, quality);
                wants.pixels.insert(layer.ssrc, pixels);
            }
        }
        wants
    }

    pub fn receive(&mut self, now: Instant, ssrc: u32, packet: Packet) -> Vec<(UserId, Whole)> {
        let Some((user, track)) = self
            .users
            .iter_mut()
            .find(|(_, track)| track.assemblies.contains_key(&ssrc))
        else {
            return Vec::new();
        };
        let wanted = track.wanted().map(|(layer, _)| layer.ssrc);
        let Some(assembly) = track.assemblies.get_mut(&ssrc) else {
            return Vec::new();
        };
        assembly.push(packet);
        let mut frames = Vec::new();
        while let Some(frame) = assembly.pop(now) {
            if track.showing != Some(ssrc) {
                if wanted != Some(ssrc) || !frame.keyframe {
                    continue;
                }
                track.showing = Some(ssrc);
            }
            frames.push((*user, frame));
        }
        if track.showing == Some(ssrc) {
            track.tidy();
        }
        frames
    }

    pub fn restart(&mut self, user: UserId) {
        if let Some(track) = self.users.get_mut(&user)
            && let Some(assembly) = track
                .showing
                .and_then(|showing| track.assemblies.get_mut(&showing))
        {
            assembly.await_keyframe();
        }
    }

    pub fn keyframes_wanted(&mut self, now: Instant) -> Vec<u32> {
        let mut wanted = Vec::new();
        for track in self.users.values_mut() {
            let layer = track.wanted().map(|(layer, _)| layer.ssrc);
            for (ssrc, assembly) in &mut track.assemblies {
                if Some(*ssrc) == layer && assembly.wants_keyframe(now) {
                    wanted.push(*ssrc);
                }
            }
        }
        wanted
    }

    pub fn due(&self) -> Option<Instant> {
        self.users
            .values()
            .filter_map(|track| {
                let (layer, _) = track.wanted()?;
                track.assemblies.get(&layer.ssrc)?.due()
            })
            .min()
    }
}

#[cfg(test)]
mod tests;
