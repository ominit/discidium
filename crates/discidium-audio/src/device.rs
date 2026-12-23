use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    BufferSize, Device, FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig,
    SupportedBufferSize, SupportedStreamConfig,
};
use rtrb::{Consumer, Producer, RingBuffer};
use tracing::{info, warn};

use crate::resample::Resampler;
use crate::{BLOCK, RATE};

const RING: usize = 48_000;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Device(#[from] cpal::Error),
    #[error("no {0} found")]
    Missing(&'static str),
    #[error("the device uses an unsupported sample format, {0}")]
    Format(SampleFormat),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Devices {
    pub inputs: Vec<DeviceInfo>,
    pub outputs: Vec<DeviceInfo>,
}

impl Devices {
    pub fn list() -> Self {
        let host = cpal::default_host();
        let read = |devices: &mut dyn Iterator<Item = Device>| {
            devices
                .filter_map(|device| {
                    Some(DeviceInfo {
                        id: device.id().ok()?.id().to_owned(),
                        name: device.description().ok()?.name().to_owned(),
                    })
                })
                .collect()
        };
        Self {
            inputs: host
                .input_devices()
                .map(|devices| read(&mut devices.filter(is_microphone)))
                .unwrap_or_default(),
            outputs: host
                .output_devices()
                .map(|mut devices| read(&mut devices))
                .unwrap_or_default(),
        }
    }
}

fn is_microphone(device: &Device) -> bool {
    device.id().is_ok_and(|id| !id.id().ends_with(".monitor"))
}

fn wanted(mut devices: impl Iterator<Item = Device>, id: Option<&str>) -> Option<Device> {
    let id = id?;
    devices.find(|device| device.id().is_ok_and(|found| found.id() == id))
}

fn configure(config: &SupportedStreamConfig) -> StreamConfig {
    let mut stream = config.config();
    let block = stream.sample_rate / 100;
    if let SupportedBufferSize::Range { min, max } = config.buffer_size() {
        stream.buffer_size = BufferSize::Fixed(block.clamp(*min, *max));
    }
    stream
}

fn at_our_rate(
    default: SupportedStreamConfig,
    supported: impl Iterator<Item = cpal::SupportedStreamConfigRange>,
) -> SupportedStreamConfig {
    if default.sample_rate() == RATE {
        return default;
    }
    supported
        .filter(|range| {
            range.channels() == default.channels()
                && range.sample_format() == default.sample_format()
        })
        .find_map(|range| range.try_with_sample_rate(RATE))
        .unwrap_or(default)
}

fn failed(flag: &Arc<AtomicBool>, what: &'static str) -> impl FnMut(cpal::Error) + Send + 'static {
    let flag = Arc::clone(flag);
    move |error| {
        warn!(%error, what, "audio device reported a problem");
        if matches!(
            error.kind(),
            cpal::ErrorKind::DeviceNotAvailable | cpal::ErrorKind::StreamInvalidated
        ) {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

pub struct Input {
    _stream: Stream,
    samples: Consumer<f32>,
    broken: Arc<AtomicBool>,
}

impl Input {
    pub fn open(id: Option<&str>) -> Result<Self, Error> {
        let host = cpal::default_host();
        let device = wanted(host.input_devices()?, id)
            .or_else(|| host.default_input_device().filter(is_microphone))
            .ok_or(Error::Missing("microphone"))?;
        let config = at_our_rate(
            device.default_input_config()?,
            device.supported_input_configs()?,
        );
        info!(device = %device, ?config, "opening the microphone");
        let (producer, samples) = RingBuffer::new(RING);
        let broken = Arc::new(AtomicBool::new(false));
        let format = config.sample_format();
        let stream = if format == SampleFormat::F32 {
            record::<f32>(&device, &config, producer, &broken)
        } else if format == SampleFormat::I16 {
            record::<i16>(&device, &config, producer, &broken)
        } else if format == SampleFormat::I32 {
            record::<i32>(&device, &config, producer, &broken)
        } else if format == SampleFormat::U8 {
            record::<u8>(&device, &config, producer, &broken)
        } else {
            return Err(Error::Format(format));
        }?;
        stream.play()?;
        Ok(Self {
            _stream: stream,
            samples,
            broken,
        })
    }

    pub fn is_broken(&self) -> bool {
        self.broken.load(Ordering::Relaxed)
    }

    pub fn take(&mut self) -> Option<[f32; BLOCK]> {
        let mut block = [0.0; BLOCK];
        self.samples.pop_entire_slice(&mut block).ok()?;
        Some(block)
    }
}

fn record<T>(
    device: &Device,
    config: &SupportedStreamConfig,
    mut samples: Producer<f32>,
    broken: &Arc<AtomicBool>,
) -> Result<Stream, Error>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels()).max(1);
    let mut resampler = Resampler::<1>::new(config.sample_rate(), RATE);
    Ok(device.build_input_stream(
        configure(config),
        move |data: &[T], _| {
            for frame in data.chunks_exact(channels) {
                let sum: f32 = frame.iter().map(|sample| f32::from_sample(*sample)).sum();
                resampler.feed([sum / channels as f32], |[sample]| {
                    let _ = samples.push(sample);
                });
            }
        },
        failed(broken, "microphone"),
        None,
    )?)
}

pub struct Output {
    _stream: Stream,
    samples: Producer<f32>,
    largest: Arc<AtomicUsize>,
    broken: Arc<AtomicBool>,
}

impl Output {
    pub fn open(id: Option<&str>) -> Result<Self, Error> {
        let host = cpal::default_host();
        let device = wanted(host.output_devices()?, id)
            .or_else(|| host.default_output_device())
            .ok_or(Error::Missing("speaker"))?;
        let config = at_our_rate(
            device.default_output_config()?,
            device.supported_output_configs()?,
        );
        info!(device = %device, ?config, "opening the speaker");
        let (samples, consumer) = RingBuffer::new(RING);
        let broken = Arc::new(AtomicBool::new(false));
        let largest = Arc::new(AtomicUsize::new(BLOCK));
        let play = Playback {
            samples: consumer,
            largest: Arc::clone(&largest),
        };
        let format = config.sample_format();
        let stream = if format == SampleFormat::F32 {
            play.start::<f32>(&device, &config, &broken)
        } else if format == SampleFormat::I16 {
            play.start::<i16>(&device, &config, &broken)
        } else if format == SampleFormat::I32 {
            play.start::<i32>(&device, &config, &broken)
        } else if format == SampleFormat::U8 {
            play.start::<u8>(&device, &config, &broken)
        } else {
            return Err(Error::Format(format));
        }?;
        stream.play()?;
        Ok(Self {
            _stream: stream,
            samples,
            largest,
            broken,
        })
    }

    pub fn is_broken(&self) -> bool {
        self.broken.load(Ordering::Relaxed)
    }

    pub fn wants_more(&self) -> bool {
        let queued = (RING - self.samples.slots()) / 2;
        queued < self.largest.load(Ordering::Relaxed) + BLOCK
    }

    pub fn put(&mut self, block: &[f32]) {
        let _ = self.samples.push_entire_slice(block);
    }
}

struct Playback {
    samples: Consumer<f32>,
    largest: Arc<AtomicUsize>,
}

impl Playback {
    fn start<T>(
        mut self,
        device: &Device,
        config: &SupportedStreamConfig,
        broken: &Arc<AtomicBool>,
    ) -> Result<Stream, Error>
    where
        T: SizedSample + FromSample<f32>,
    {
        let channels = usize::from(config.channels()).max(1);
        let rate = config.sample_rate();
        let mut resampler = Resampler::<2>::new(RATE, rate);
        Ok(device.build_output_stream(
            configure(config),
            move |data: &mut [T], _| {
                let frames = data.len() / channels;
                self.largest
                    .fetch_max(in_our_rate(frames, rate), Ordering::Relaxed);
                for frame in data.chunks_exact_mut(channels) {
                    let [left, right] = resampler.pull(|| {
                        let mut pair = [0.0; 2];
                        let _ = self.samples.pop_entire_slice(&mut pair);
                        pair
                    });
                    write_frame(frame, left, right);
                }
            },
            failed(broken, "speaker"),
            None,
        )?)
    }
}

fn in_our_rate(frames: usize, rate: u32) -> usize {
    let frames = u64::try_from(frames).unwrap_or(u64::MAX);
    let scaled = frames.saturating_mul(u64::from(RATE)) / u64::from(rate.max(1));
    usize::try_from(scaled).unwrap_or(usize::MAX).min(RING / 4)
}

fn write_frame<T: Sample + FromSample<f32>>(frame: &mut [T], left: f32, right: f32) {
    match frame {
        [only] => *only = T::from_sample(f32::midpoint(left, right)),
        [first, second, ..] => {
            *first = T::from_sample(left);
            *second = T::from_sample(right);
        }
        [] => {}
    }
}
