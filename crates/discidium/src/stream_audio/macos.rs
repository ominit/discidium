use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError, TryLockError};

use discidium_audio::StreamEncoder;
use screencapturekit::prelude::{
    CMSampleBuffer, ErrorHandler, SCContentFilter, SCError, SCRunningApplication,
    SCShareableContent, SCStream, SCStreamConfiguration, SCStreamOutputType,
};

use super::{App, Playback};

const CAPACITY: usize = 3 * StreamEncoder::SAMPLES / 2;

fn pid(app: &SCRunningApplication) -> Option<u32> {
    u32::try_from(app.process_id()).ok().filter(|id| *id != 0)
}

pub(super) fn apps() -> Result<Vec<App>, String> {
    let content = SCShareableContent::get().map_err(|error| error.to_string())?;
    let mut apps: Vec<_> = content
        .applications()
        .iter()
        .filter_map(|app| {
            let pid = pid(app)?;
            let name = app.application_name();
            (pid != std::process::id() && !name.is_empty()).then_some(App { pid, name })
        })
        .collect();
    apps.sort_by_cached_key(|app| (app.name.to_lowercase(), app.pid));
    Ok(apps)
}

pub(super) fn window_pid(window_number: u32) -> Option<u32> {
    let window = SCShareableContent::get()
        .ok()?
        .windows()
        .into_iter()
        .find(|window| window.window_id() == window_number)?;
    pid(&window.owning_application()?)
}

fn filter(playback: &Playback) -> Result<SCContentFilter, String> {
    let (selected, exclude) = match playback {
        Playback::Include(apps) if apps.is_empty() => return Err("Choose an app to share.".into()),
        Playback::Include(apps) => (apps, false),
        Playback::Exclude(apps) => (apps, true),
        Playback::Default | Playback::Device(_) => return Err("Expected an app selection.".into()),
    };
    let content = SCShareableContent::get().map_err(|error| error.to_string())?;
    let display = content
        .displays()
        .into_iter()
        .next()
        .ok_or("No display available for app audio capture.")?;
    let running = content.applications();
    let mut apps = Vec::new();
    for app in selected {
        let target = running
            .iter()
            .find(|candidate| pid(candidate) == Some(app.pid))
            .ok_or_else(|| format!("{} is no longer available to share.", app.name))?;
        apps.push(target);
    }
    let builder = SCContentFilter::create().with_display(&display);
    let builder = if exclude {
        let own_pid = std::process::id();
        if !selected.iter().any(|app| app.pid == own_pid)
            && let Some(own) = running.iter().find(|app| pid(app) == Some(own_pid))
        {
            apps.push(own);
        }
        builder.with_excluding_applications(&apps, &[])
    } else {
        builder.with_including_applications(&apps, &[])
    };
    builder.build().map_err(|error| error.to_string())
}

struct Audio {
    frames: VecDeque<[f32; 2]>,
    error: Option<String>,
}

impl Audio {
    fn push(&mut self, pair: [[u8; 4]; 2]) {
        if self.frames.len() == CAPACITY {
            self.frames.pop_front();
        }
        self.frames.push_back(pair.map(f32::from_le_bytes));
    }

    fn append(&mut self, sample: &CMSampleBuffer) -> Result<(), String> {
        let frames = sample.num_samples();
        if frames == 0 {
            return Ok(());
        }
        let bytes = u32::try_from(frames)
            .ok()
            .and_then(|count| count.checked_mul(4))
            .ok_or("Invalid app audio frame count.")?;
        let format = sample
            .format_description()
            .ok_or("Missing app audio format.")?;
        if !format.is_pcm()
            || !format.audio_is_float()
            || format.audio_is_big_endian()
            || format.audio_bits_per_channel() != Some(32)
            || format.audio_sample_rate() != Some(48_000.0)
            || format.audio_channel_count() != Some(2)
        {
            return Err("Expected 48 kHz stereo float audio from ScreenCaptureKit.".into());
        }
        let buffers = sample
            .audio_buffer_list()
            .map_err(|status| format!("Could not read app audio: {status}"))?;
        match (buffers.get(0), buffers.get(1)) {
            (Some(stereo), None)
                if stereo.number_channels == 2
                    && bytes.checked_mul(2) == Some(stereo.data_bytes_size) =>
            {
                let (samples, _) = stereo.data().as_chunks::<4>();
                for &pair in samples.as_chunks::<2>().0 {
                    self.push(pair);
                }
            }
            (Some(left), Some(right))
                if buffers.num_buffers() == 2
                    && left.number_channels == 1
                    && right.number_channels == 1
                    && left.data_bytes_size == bytes
                    && right.data_bytes_size == bytes =>
            {
                let (left, _) = left.data().as_chunks::<4>();
                let (right, _) = right.data().as_chunks::<4>();
                for (&l, &r) in left.iter().zip(right) {
                    self.push([l, r]);
                }
            }
            _ => return Err("Unexpected app audio buffer layout.".into()),
        }
        Ok(())
    }
}

pub(super) struct Capture {
    stream: SCStream,
    audio: Arc<Mutex<Audio>>,
}

impl Capture {
    pub(super) fn open(playback: &Playback) -> Result<Self, String> {
        let filter = filter(playback)?;
        let config = SCStreamConfiguration::new()
            .with_width(2)
            .with_height(2)
            .with_fps(1)
            .with_captures_audio(true)
            .with_excludes_current_process_audio(true)
            .with_sample_rate(48_000)
            .with_channel_count(2);
        if !config.captures_audio() || !config.excludes_current_process_audio() {
            return Err("App audio sharing requires macOS 13 or later.".into());
        }
        let audio = Arc::new(Mutex::new(Audio {
            frames: VecDeque::with_capacity(CAPACITY),
            error: None,
        }));
        let stopped = Arc::clone(&audio);
        let delegate = ErrorHandler::new(move |error: SCError| {
            stopped.lock().unwrap_or_else(PoisonError::into_inner).error = Some(error.to_string());
        });
        let mut stream = SCStream::new_with_delegate(&filter, &config, delegate)
            .map_err(|error| error.to_string())?;
        let output = Arc::clone(&audio);
        stream
            .add_output_handler(
                move |sample: CMSampleBuffer, _| {
                    let mut audio = output.lock().unwrap_or_else(PoisonError::into_inner);
                    if audio.error.is_none()
                        && let Err(error) = audio.append(&sample)
                    {
                        audio.error = Some(error);
                    }
                },
                SCStreamOutputType::Audio,
            )
            .map_err(|error| error.to_string())?;
        stream.start_capture().map_err(|error| error.to_string())?;
        Ok(Self { stream, audio })
    }

    pub(super) fn read(
        &mut self,
        samples: &mut [f32; StreamEncoder::SAMPLES],
    ) -> Result<bool, String> {
        let mut audio = match self.audio.try_lock() {
            Ok(audio) => audio,
            Err(TryLockError::WouldBlock) => return Ok(false),
            Err(TryLockError::Poisoned(error)) => return Err(error.to_string()),
        };
        if let Some(error) = &audio.error {
            return Err(error.clone());
        }
        let (output, _) = samples.as_chunks_mut::<2>();
        let count = output.len();
        if audio.frames.len() < count {
            return Ok(false);
        }
        for (pair, frame) in output.iter_mut().zip(audio.frames.drain(..count)) {
            *pair = frame;
        }
        drop(audio);
        Ok(true)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.stream.stop_capture();
    }
}
