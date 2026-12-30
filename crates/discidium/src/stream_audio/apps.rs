use discidium_audio::StreamEncoder;
use flexaudio_core::process_list::normalize_process_list;
use flexaudio_core::types::ProcessMode;
use flexaudio_core::{CaptureBackend, Event, RawConsumer, RawSink, raw_ring};

#[cfg(target_os = "linux")]
use flexaudio_os_linux::{PwProcessBackend as Process, PwSystemBackend, list_processes};
#[cfg(windows)]
use flexaudio_os_windows::{WasapiProcessBackend as Process, list_processes};

use super::{App, Playback, SAMPLE_RATE};

#[cfg(any(test, windows))]
mod trees;
#[cfg(windows)]
mod windows;

const SAMPLES: usize = StreamEncoder::SAMPLES;

pub(super) fn apps() -> Result<Vec<App>, String> {
    let raw = list_processes().map_err(|e| format!("Couldn't list apps: {e}"))?;
    Ok(normalize_process_list(raw, Some(std::process::id()))
        .into_iter()
        .map(|app| App {
            pid: app.pid,
            name: app.name,
        })
        .collect())
}

#[cfg(windows)]
pub(super) fn window_pid(number: u32) -> Option<u32> {
    if !matches!(
        flexaudio_os_windows::capabilities()
            .sources
            .process
            .availability,
        flexaudio_core::Availability::Supported
    ) {
        return None;
    }
    let mut pid = None;
    winsafe::EnumWindows(|window| {
        if window.ptr() as usize == number as usize {
            pid = Some(window.GetWindowThreadProcessId().1);
        }
        true
    })
    .ok()?;
    pid
}

struct Track {
    backend: Box<dyn CaptureBackend>,
    samples: RawConsumer,
}

impl Track {
    fn open(mut backend: impl CaptureBackend + 'static) -> Result<Self, String> {
        if backend.native_format() != (SAMPLE_RATE, 2) {
            return Err("This app doesn't support stereo capture at 48 kHz.".to_owned());
        }
        let (output, samples) = raw_ring(SAMPLES * 5);
        backend
            .start(RawSink::new(output, SAMPLE_RATE, 2))
            .map_err(|error| format!("Could not capture app audio: {error}"))?;
        Ok(Self {
            backend: Box::new(backend),
            samples,
        })
    }

    fn check(&mut self) -> Result<(), String> {
        while let Some(event) = self.backend.poll_event() {
            if let Event::PermissionDenied { detail, .. } | Event::Error(detail) = event {
                return Err(detail);
            }
            if let Event::TerminalError { error } | Event::RecoverableError { error } = event {
                return Err(error.to_string());
            }
            if matches!(event, Event::DeviceLost) {
                return Err("App audio disconnected.".into());
            }
        }
        Ok(())
    }
}

impl Drop for Track {
    fn drop(&mut self) {
        self.backend.stop();
    }
}

pub(super) struct Capture {
    tracks: Vec<(u32, Track)>,
    #[cfg(windows)]
    watch: Option<windows::Watch>,
}

impl Capture {
    pub(super) fn open(playback: &Playback) -> Result<Self, String> {
        let tracks = match playback {
            Playback::Include(apps) => {
                #[cfg(windows)]
                let pids = windows::included(apps)?;
                #[cfg(target_os = "linux")]
                let pids = apps
                    .iter()
                    .map(|app| app.pid)
                    .collect::<std::collections::BTreeSet<_>>();
                pids.into_iter()
                    .map(|pid| {
                        Track::open(Process::new(pid, ProcessMode::Include))
                            .map(|track| (pid, track))
                    })
                    .collect::<Result<Vec<_>, _>>()?
            }
            #[cfg(target_os = "linux")]
            Playback::Exclude(apps) => {
                let pids = apps.iter().map(|app| app.pid).collect();
                vec![(
                    0,
                    Track::open(PwSystemBackend::new(true, None).with_exclude_pids(pids))?,
                )]
            }
            #[cfg(windows)]
            Playback::Exclude(apps) if apps.is_empty() => {
                let pid = std::process::id();
                vec![(pid, Track::open(Process::new(pid, ProcessMode::Exclude))?)]
            }
            #[cfg(windows)]
            Playback::Exclude(apps) => {
                return Ok(Self {
                    watch: Some(windows::Watch::start(apps.clone())?),
                    tracks: Vec::new(),
                });
            }
            Playback::Default | Playback::Device(_) => {
                return Err("Select an app audio source.".into());
            }
        };
        Ok(Self {
            tracks,
            #[cfg(windows)]
            watch: None,
        })
    }

    pub(super) fn read(&mut self, samples: &mut [f32; SAMPLES]) -> Result<bool, String> {
        #[cfg(windows)]
        if let Some(watch) = &self.watch {
            watch.update(&mut self.tracks)?;
        }
        for (_, track) in &mut self.tracks {
            track.check()?;
        }
        Ok(mix(
            self.tracks.iter_mut().map(|(_, track)| &mut track.samples),
            samples,
        ))
    }
}

fn mix<'a>(sources: impl Iterator<Item = &'a mut RawConsumer>, out: &mut [f32; SAMPLES]) -> bool {
    let mut ready = false;
    let mut frame = [0.0; SAMPLES];
    for source in sources {
        if source.available() < SAMPLES {
            continue;
        }
        while source.available() >= 3 * SAMPLES {
            source.pop_slice(&mut frame);
        }
        if source.pop_slice(&mut frame) == SAMPLES {
            ready = true;
            for (sum, sample) in out.iter_mut().zip(frame) {
                *sum += sample;
            }
        }
    }
    if ready {
        for sample in out {
            *sample = sample.clamp(-1.0, 1.0);
        }
    }
    ready
}

#[cfg(test)]
mod tests;
