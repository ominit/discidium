use discidium_voice::{MAX_VIDEO_BITRATE, Turn, VideoFrame};
use vp8_encoder::{EncodeError, EncoderConfig, Picture as Planar};

use crate::{FRAME_BOUNDS, MOST_PIXELS, Picture, Quality, Resolution};

const KEYFRAME_TICKS: u32 = 2 * 90_000;
const MAX_VP8_DIMENSION: u32 = 16_383;

#[derive(Default)]
pub struct Encoder {
    screen: Option<Quality>,
    vp8: Option<Box<vp8_encoder::Encoder>>,
    last_keyframe: u32,
    chroma: Vec<u8>,
    scaled: Vec<u8>,
}

impl Encoder {
    pub fn screen(quality: Quality) -> Self {
        Self {
            screen: Some(quality),
            ..Self::default()
        }
    }

    pub fn encode(
        &mut self,
        picture: &Picture,
        time: u32,
        force_keyframe: bool,
    ) -> Result<Option<VideoFrame>, EncodeError> {
        let mut source = planar(picture, &mut self.chroma).ok_or(EncodeError::InvalidPicture)?;
        let quality = self.screen.unwrap_or_default();
        let (width, height) = size(source.width, source.height, quality.resolution);
        if (width, height) != (source.width, source.height) {
            self.scaled.clear();
            vp8_encoder::scale_i420(&source, width, height, &mut self.scaled);
            source = Planar::from_i420(&self.scaled, width, height)
                .ok_or(EncodeError::InvalidPicture)?;
        }

        let fps = quality.frame_rate.fps();
        let mut config = EncoderConfig::new(width, height, fps, MAX_VIDEO_BITRATE);
        if self.screen.is_some() {
            config.max_bitrate_bps = MAX_VIDEO_BITRATE;
        }
        let encoder = match &mut self.vp8 {
            Some(encoder) if encoder.config() == &config => encoder,
            slot => slot.insert(Box::new(vp8_encoder::Encoder::new(config)?)),
        };
        let due = time.wrapping_sub(self.last_keyframe) >= KEYFRAME_TICKS;
        let Some(frame) = encoder.encode(&source, force_keyframe || due)? else {
            return Ok(None);
        };
        if frame.keyframe {
            self.last_keyframe = time;
        }
        Ok(Some(VideoFrame {
            width,
            height,
            fps,
            time,
            keyframe: frame.keyframe,
            data: frame.data,
        }))
    }
}

fn planar<'a>(picture: &'a Picture, chroma: &'a mut Vec<u8>) -> Option<Planar<'a>> {
    let [y, uv] = &picture.planes;
    let y_stride = usize::try_from(picture.width).ok()?;
    let rows = usize::try_from(picture.height).ok()?;
    let uv_stride = y_stride.div_ceil(2);
    let pairs = uv_stride.checked_mul(rows.div_ceil(2))?;
    if picture.turn != Turn::Upright
        || y_stride < 2
        || rows < 2
        || y.len() != y_stride.checked_mul(rows)?
        || uv.len() != pairs.checked_mul(2)?
    {
        return None;
    }

    chroma.resize(uv.len(), 0);
    let (u, v) = chroma.split_at_mut(pairs);
    let (samples, _) = uv.as_chunks::<2>();
    for ([blue, red], (cb, cr)) in samples.iter().zip(u.iter_mut().zip(v.iter_mut())) {
        *cb = *blue;
        *cr = *red;
    }
    Some(Planar {
        width: picture.width & !1,
        height: picture.height & !1,
        y,
        u,
        v,
        y_stride,
        uv_stride,
    })
}

fn size(width: u32, height: u32, resolution: Resolution) -> (u32, u32) {
    let (long, short) = match resolution {
        Resolution::P480 => (854, 480),
        Resolution::P720 => (1280, 720),
        Resolution::P1080 => (1920, 1080),
        Resolution::P1440 => (2560, 1440),
        Resolution::Source => {
            if width.max(height) <= MAX_VP8_DIMENSION && width.saturating_mul(height) <= MOST_PIXELS
            {
                return (width, height);
            }
            FRAME_BOUNDS
        }
    };
    let (max_width, max_height) = if width >= height {
        (long, short)
    } else {
        (short, long)
    };
    let fit = |side: u32, other: u32, limit: u32, other_limit: u32| {
        let scaled = u64::from(side) * u64::from(other_limit) / u64::from(other);
        let bound = u32::try_from(scaled + 1).unwrap_or(u32::MAX);
        side.min(limit).min(bound).max(2) & !1
    };
    (
        fit(width, height, max_width, max_height),
        fit(height, width, max_height, max_width),
    )
}

#[cfg(test)]
mod tests;
