use std::collections::BTreeMap;

use rune::Color;
use rune::image::Image;

use super::Images;

const SAMPLES: usize = 4096;
const SHADES: std::ops::RangeInclusive<f32> = 0.22..=0.34;

pub fn darkened(color: Color) -> Color {
    let [light, a, b, _] = color.to_oklab();
    let dark = (light * 0.42).clamp(*SHADES.start(), *SHADES.end());
    let share = if light > dark { dark / light } else { 1.0 };
    Color::from_oklab_mapped([dark, a * share, b * share, 1.0])
}

fn dominant(rgba: &[u8]) -> Option<Color> {
    let pixels = rgba.as_chunks::<4>().0;
    let step = pixels.len().div_ceil(SAMPLES).max(1);
    let mut shades = BTreeMap::<[u8; 3], (u32, [u32; 3])>::new();
    for [red, green, blue, alpha] in pixels.iter().step_by(step) {
        if *alpha < 128 {
            continue;
        }
        let shade = shades.entry([red >> 5, green >> 5, blue >> 5]).or_default();
        shade.0 += 1;
        for (sum, part) in shade.1.iter_mut().zip([red, green, blue]) {
            *sum += u32::from(*part);
        }
    }
    let (count, sums) = shades.into_values().max_by_key(|(count, _)| *count)?;
    let [red, green, blue] = sums.map(|sum| u8::try_from(sum / count).unwrap_or(u8::MAX));
    Some(Color::srgb_u8(red, green, blue))
}

impl Images {
    pub fn tint(&self, url: &str) -> Option<Color> {
        self.tints.get(url).copied()
    }

    pub fn mix_tint(&mut self, url: &str) -> bool {
        if self.tints.contains_key(url) {
            return false;
        }
        let decoded = self.images.get(url).and_then(Image::to_rgba);
        let Some(color) = decoded.and_then(|(_, _, rgba)| dominant(&rgba)) else {
            return false;
        };
        self.tints.insert(url.to_owned(), darkened(color));
        true
    }
}

#[cfg(test)]
mod tests;
