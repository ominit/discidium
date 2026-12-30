use discidium_core::Session;
use discidium_core::model::ChannelId;
use discidium_video::{FrameRate, Quality, Resolution};

#[derive(Clone, Copy)]
pub struct Limits {
    nitro: bool,
    hd: bool,
    fast: bool,
}

impl Limits {
    pub(super) fn for_call(session: &Session, channel: ChannelId) -> Self {
        let cache = session.cache();
        let plan = cache.me().and_then(|me| me.premium_type);
        Self::new(plan, cache.stream_boost(channel))
    }

    const fn new(plan: Option<u8>, boost: u8) -> Self {
        let nitro = matches!(plan, Some(super::super::NITRO));
        let hd = nitro || matches!(plan, Some(1)) || boost >= 2;
        Self {
            nitro,
            hd,
            fast: hd || boost >= 1,
        }
    }

    pub const fn resolution(self, resolution: Resolution) -> bool {
        match resolution {
            Resolution::P480 | Resolution::P720 => true,
            Resolution::P1080 => self.hd,
            Resolution::P1440 | Resolution::Source => self.nitro,
        }
    }

    pub const fn max_fps(self) -> u32 {
        if self.fast {
            FrameRate::Fps60.fps()
        } else {
            FrameRate::Fps30.fps()
        }
    }

    pub(super) const fn allows(self, quality: Quality) -> bool {
        self.resolution(quality.resolution) && quality.frame_rate.fps() <= self.max_fps()
    }
}

#[cfg(test)]
mod tests;
