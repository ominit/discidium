use std::sync::mpsc::{Receiver, TryRecvError, channel};

use rune::media::{AudioOutputDevice, list_audio_output_devices};

use super::{Chooser, State};
use crate::state::Backend;
use crate::stream_audio::{self, App, Playback};

pub type WindowInfo = Receiver<Option<(App, Option<rune::Pixels>)>>;

fn app_icon(pid: u32) -> Option<rune::Pixels> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

    let mut system = System::new().ok()?;
    let pid = Pid::from_u32(pid);
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        false,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
    );
    let path = system.process(pid)?.exe()?;
    #[cfg(target_os = "macos")]
    let path = path
        .ancestors()
        .find(|p| p.extension().is_some_and(|ext| ext == "app"))?;
    let (w, h, pixels) = rune::image::app_icon_rgba(path, 44).ok()?;
    Some(rune::Pixels::from_rgba(w, h, pixels))
}

pub(super) fn window_audio(backend: &Backend, number: u32, name: String) -> WindowInfo {
    let (send, receive) = channel();
    let wake = backend.wake.clone();
    backend.runtime.spawn_blocking(move || {
        let app = stream_audio::window_pid(number).map(|pid| (App { pid, name }, app_icon(pid)));
        if send.send(app).is_ok() {
            wake();
        }
    });
    receive
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AudioMode {
    #[default]
    Off,
    Include,
    Exclude,
    Device,
}

struct Inventory {
    apps: Result<Vec<App>, String>,
    devices: Vec<AudioOutputDevice>,
}

#[derive(Default, PartialEq, Eq)]
pub(super) struct Routing {
    pub playback: Option<Playback>,
    pub media: bool,
}

impl Routing {
    pub fn edit(&self) -> Outputs {
        let mut outputs = Outputs {
            media: self.media,
            ..Outputs::default()
        };
        outputs.mode = match &self.playback {
            None => AudioMode::Off,
            Some(Playback::Default) => AudioMode::Device,
            Some(Playback::Device(device)) => {
                outputs.device = Some(device.clone());
                AudioMode::Device
            }
            Some(Playback::Include(apps)) => {
                outputs.selected.clone_from(apps);
                AudioMode::Include
            }
            Some(Playback::Exclude(apps)) => {
                outputs.selected.clone_from(apps);
                AudioMode::Exclude
            }
        };
        outputs.apps.clone_from(&outputs.selected);
        outputs.devices.extend(outputs.device.clone());
        outputs
    }
}

#[derive(Default)]
pub struct Outputs {
    pub mode: AudioMode,
    pub selected: Vec<App>,
    pub media: bool,
    pub device: Option<AudioOutputDevice>,
    pub apps: Vec<App>,
    pub devices: Vec<AudioOutputDevice>,
    pub error: Option<String>,
    requested: bool,
    pending: Option<Receiver<Inventory>>,
}

impl Outputs {
    pub fn select_mode(&mut self, mode: AudioMode) {
        if self.mode != mode {
            self.mode = mode;
            self.selected.clear();
            self.media = false;
        }
    }

    fn load(&mut self, backend: &Backend) {
        if self.requested || !backend.audio || self.mode == AudioMode::Off {
            return;
        }
        self.requested = true;
        let (sender, receiver) = channel();
        self.pending = Some(receiver);
        let wake = backend.wake.clone();
        backend.runtime.spawn_blocking(move || {
            let inventory = Inventory {
                apps: stream_audio::apps(),
                devices: if cfg!(target_os = "macos") {
                    Vec::new()
                } else {
                    list_audio_output_devices()
                },
            };
            if sender.send(inventory).is_ok() {
                wake();
            }
        });
    }

    pub const fn loading(&self) -> bool {
        self.pending.is_some()
    }

    fn poll(&mut self) -> bool {
        let Some(receiver) = &self.pending else {
            return false;
        };
        let inventory = match receiver.try_recv() {
            Ok(inventory) => inventory,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Inventory {
                apps: Err("Could not load audio sources.".into()),
                devices: Vec::new(),
            },
        };
        self.pending = None;
        self.devices = inventory.devices;
        match inventory.apps {
            Ok(mut apps) => {
                for known in self.apps.iter().chain(&self.selected) {
                    if !apps.iter().any(|app| app.pid == known.pid) {
                        apps.insert(0, known.clone());
                    }
                }
                apps.sort_by_cached_key(|app| (app.name.to_lowercase(), app.pid));
                self.apps = apps;
            }
            Err(error) => self.error = Some(error),
        }
        true
    }

    pub fn valid(&self) -> bool {
        match self.mode {
            AudioMode::Include if self.selected.is_empty() => self.media,
            AudioMode::Include | AudioMode::Exclude => self.error.is_none() && !self.loading(),
            AudioMode::Off | AudioMode::Device => true,
        }
    }

    pub(super) fn routing(self) -> Routing {
        let playback = match self.mode {
            AudioMode::Off => None,
            AudioMode::Include => Some(Playback::Include(self.selected)),
            AudioMode::Exclude => Some(Playback::Exclude(self.selected)),
            AudioMode::Device => Some(self.device.map_or(Playback::Default, Playback::Device)),
        };
        Routing {
            playback,
            media: self.media,
        }
    }
}

impl Chooser {
    pub(super) fn poll_audio(&mut self, backend: &Backend) -> bool {
        let mut changed = false;
        if let Some(window) = &self.window_audio {
            match window.try_recv() {
                Ok(Some((app, icon))) => {
                    self.app_icon = icon;
                    if app.pid != 0 && app.pid != std::process::id() {
                        self.outputs.mode = AudioMode::Include;
                        self.outputs.apps.push(app.clone());
                        self.outputs.selected.push(app);
                    }
                }
                Err(TryRecvError::Empty) => return false,
                Ok(None) | Err(TryRecvError::Disconnected) => {}
            }
            self.window_audio = None;
            changed = true;
        }
        self.outputs.load(backend);
        self.outputs.poll() || changed
    }

    pub fn audio_ready(&self) -> bool {
        self.window_audio.is_none() && self.outputs.valid()
    }
}

impl State {
    pub fn edit_stream_audio(&mut self, change: impl FnOnce(&mut Outputs)) {
        if let Some(chooser) = &mut self.broadcast.chooser {
            change(&mut chooser.outputs);
            chooser.outputs.load(&self.backend);
        }
    }
}
