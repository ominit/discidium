use std::io::Cursor;
use std::sync::Arc;
use std::time::Duration;

use opus::Channels;
use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as Unreadable;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::packet::Packet;
use symphonia::core::units::{Time, TimeBase};

use crate::RATE;
use crate::resample::Resampler;

const LONGEST_FRAME: usize = 5_760;
const OPUS_PRE_ROLL: Duration = Duration::from_millis(80);
const MOST_BROKEN: usize = 50;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the file has no sound in it")]
    Silent,
    #[error("this kind of audio isn't supported")]
    Unsupported,
    #[error("the file is damaged")]
    Damaged,
}

enum Decoder {
    Opus(opus::Decoder, Vec<f32>),
    Other(Box<dyn AudioDecoder>),
}

pub struct Track {
    format: Box<dyn FormatReader>,
    decoder: Decoder,
    id: u32,
    time_base: TimeBase,
    pub length: Option<f64>,
    resampler: Option<(u32, Resampler<2>)>,
    raw: Vec<f32>,
    skip_to: Option<f64>,
    broken: usize,
}

pub struct Sound {
    pub at: f64,
    pub frames: Vec<[f32; 2]>,
}

fn stereo(raw: &[f32], channels: usize) -> impl Iterator<Item = [f32; 2]> {
    raw.chunks_exact(channels.max(1)).map(|frame| match frame {
        [only] => [*only, *only],
        [left, right, ..] => [*left, *right],
        [] => [0.0; 2],
    })
}

impl Track {
    pub fn open(bytes: Arc<[u8]>, name: &str) -> Result<Self, Error> {
        let mut hint = Hint::new();
        if let Some((_, ending)) = name.rsplit_once('.') {
            hint.with_extension(ending);
        }
        let source = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
        let format = symphonia::default::get_probe()
            .probe(
                &hint,
                source,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .map_err(|_unknown| Error::Unsupported)?;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or(Error::Silent)?;
        let codec = track
            .codec_params
            .as_ref()
            .and_then(|codec| codec.audio())
            .ok_or(Error::Unsupported)?;
        let decoder = if codec.codec == CODEC_ID_OPUS {
            let decoder =
                opus::Decoder::new(RATE, Channels::Stereo).map_err(|_error| Error::Unsupported)?;
            Decoder::Opus(decoder, vec![0.0; LONGEST_FRAME * 2])
        } else {
            let decoder = symphonia::default::get_codecs()
                .make_audio_decoder(codec, &AudioDecoderOptions::default())
                .map_err(|_unknown| Error::Unsupported)?;
            Decoder::Other(decoder)
        };
        let time_base = track
            .time_base
            .or_else(|| TimeBase::try_from_recip(codec.sample_rate?))
            .ok_or(Error::Damaged)?;
        let length = track
            .duration
            .and_then(|length| time_base.calc_duration(length))
            .map(|length| length.as_secs_f64())
            .filter(|length| *length > 0.0);
        let id = track.id;
        Ok(Self {
            format,
            decoder,
            id,
            time_base,
            length,
            resampler: None,
            raw: Vec::new(),
            skip_to: None,
            broken: 0,
        })
    }

    pub fn seek(&mut self, seconds: f64) -> Result<(), Error> {
        let pre_roll = match self.decoder {
            Decoder::Opus(..) => OPUS_PRE_ROLL.as_secs_f64(),
            Decoder::Other(_) => 0.0,
        };
        let time = Time::try_from_secs_f64((seconds - pre_roll).max(0.0)).ok_or(Error::Damaged)?;
        let to = SeekTo::Time {
            time,
            track_id: Some(self.id),
        };
        self.format
            .seek(SeekMode::Accurate, to)
            .map_err(|_error| Error::Damaged)?;
        match &mut self.decoder {
            Decoder::Opus(decoder, _) => {
                decoder.reset_state().map_err(|_error| Error::Damaged)?;
            }
            Decoder::Other(decoder) => decoder.reset(),
        }
        self.resampler = None;
        self.skip_to = Some(seconds);
        Ok(())
    }

    pub fn next_sound(&mut self) -> Result<Option<Sound>, Error> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) | Err(Unreadable::IoError(_) | Unreadable::ResetRequired) => {
                    return Ok(None);
                }
                Err(_) => return Err(Error::Damaged),
            };
            if packet.track_id != self.id {
                continue;
            }
            let Some(rate) = self.decode(&packet) else {
                self.broken += 1;
                if self.broken > MOST_BROKEN {
                    return Err(Error::Damaged);
                }
                continue;
            };
            self.broken = 0;
            let start = self.time_base.calc_time_saturating(packet.pts);
            let mut sound = Sound {
                at: start.as_secs_f64().max(0.0),
                frames: self.at_our_rate(rate),
            };
            if let Some(wanted) = self.skip_to {
                let early = Duration::try_from_secs_f64(wanted - sound.at).unwrap_or_default();
                let early = usize::try_from(early.as_micros() * u128::from(RATE) / 1_000_000)
                    .unwrap_or(usize::MAX);
                if early >= sound.frames.len() {
                    continue;
                }
                sound.frames.drain(..early);
                sound.at = sound.at.max(wanted);
                self.skip_to = None;
            }
            if !sound.frames.is_empty() {
                return Ok(Some(sound));
            }
        }
    }

    fn decode(&mut self, packet: &Packet) -> Option<u32> {
        self.raw.clear();
        match &mut self.decoder {
            Decoder::Opus(decoder, scratch) => {
                let samples = decoder.decode_float(&packet.data, scratch, false).ok()?;
                let skipped = usize::try_from(packet.trim_start.get()).ok()?.min(samples);
                let cut = usize::try_from(packet.trim_end.get()).ok()?;
                let end = samples.saturating_sub(cut).max(skipped);
                self.raw.extend(scratch.get(skipped * 2..end * 2)?);
                Some(RATE)
            }
            Decoder::Other(decoder) => {
                let sound = decoder.decode(packet).ok()?;
                let mut interleaved: Vec<f32> = Vec::new();
                sound.copy_to_vec_interleaved(&mut interleaved);
                let channels = sound.spec().channels().count();
                self.raw.extend(stereo(&interleaved, channels).flatten());
                Some(sound.spec().rate())
            }
        }
    }

    fn at_our_rate(&mut self, rate: u32) -> Vec<[f32; 2]> {
        let frames = self.raw.as_chunks::<2>().0;
        if rate == RATE {
            return frames.to_vec();
        }
        if self
            .resampler
            .as_ref()
            .is_none_or(|(from, _)| *from != rate)
        {
            self.resampler = Some((rate, Resampler::new(rate, RATE)));
        }
        let mut resampled = Vec::with_capacity(frames.len() * 2);
        if let Some((_, resampler)) = &mut self.resampler {
            for frame in frames {
                resampler.feed(*frame, |frame| resampled.push(frame));
            }
        }
        resampled
    }
}

#[cfg(test)]
pub(crate) mod tests;
