use std::sync::mpsc::{Receiver, TryRecvError, channel};

use rune::{
    Camera, CameraConfig, MediaPermission, NativeSurface, ScreenCapture, ScreenCaptureConfig,
    ScreenListOptions, ScreenPickerKind, ScreenSource, ScreenTarget,
};

use super::Kind;
use crate::state::Wake;

pub struct Choice {
    pub name: String,
    pub screen: bool,
    id: Option<String>,
}

pub enum Capture {
    Camera(Camera),
    Screen(ScreenCapture),
}

impl Capture {
    pub fn surface(&self) -> &NativeSurface {
        match self {
            Self::Camera(camera) => camera.surface(),
            Self::Screen(screen) => screen.surface(),
        }
    }

    pub(super) fn problem(&self) -> Option<String> {
        match self {
            Self::Camera(camera) if camera.is_stopped() => Some(camera.last_error().map_or_else(
                || "Your camera stopped.".to_owned(),
                |error| error.message().to_owned(),
            )),
            Self::Screen(screen) if !screen.is_active() => Some(screen.last_error().map_or_else(
                || "Screen sharing stopped.".to_owned(),
                |error| error.message().to_owned(),
            )),
            Self::Screen(_) | Self::Camera(_) => None,
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        match self {
            Self::Camera(camera) => camera.stop(),
            Self::Screen(screen) => screen.stop(),
        }
    }
}

type Choices = Result<Vec<Choice>, String>;

pub enum Picker {
    Warning,
    Loading(Receiver<Choices>),
    List(Vec<Choice>),
    Preview {
        capture: Capture,
        ready: bool,
        label: String,
    },
    Problem(String),
}

impl Picker {
    pub(super) fn open(kind: Kind, wake: Wake) -> Self {
        let (sender, receiver) = channel();
        let send = move |choices| {
            if sender.send(choices).is_ok() {
                wake();
            }
        };
        match kind {
            Kind::Camera => Camera::request_permission(move |permission| {
                if permission != MediaPermission::Granted {
                    send(Err(
                        "Allow camera access in your system settings, then try again.".to_owned(),
                    ));
                    return;
                }
                Camera::devices_async(move |devices| {
                    let mut choices: Vec<_> = devices
                        .into_iter()
                        .map(|device| Choice {
                            name: device.name,
                            id: Some(device.id),
                            screen: false,
                        })
                        .collect();
                    if choices.is_empty() {
                        choices.push(Choice {
                            name: "Default camera".to_owned(),
                            id: None,
                            screen: false,
                        });
                    }
                    send(Ok(choices));
                });
            }),
            Kind::Screen if ScreenCapture::picker_kind() == ScreenPickerKind::SystemOwned => {
                return Self::preview(
                    kind,
                    None,
                    "Screen or window selected by your desktop".into(),
                );
            }
            Kind::Screen => ScreenCapture::request_permission(move |permission| {
                if permission != MediaPermission::Granted {
                    send(Err(
                        "Allow screen recording in your system settings, then try again."
                            .to_owned(),
                    ));
                    return;
                }
                ScreenSource::list(ScreenListOptions::default(), move |sources| {
                    if sources.is_empty() {
                        send(Err(
                            "There are no windows or displays available to share.".into()
                        ));
                        return;
                    }
                    send(Ok(sources
                        .into_iter()
                        .map(|source| Choice {
                            name: source.title,
                            screen: source.kind == rune::ScreenSourceKind::Display,
                            id: Some(source.id),
                        })
                        .collect()));
                });
            }),
        }
        Self::Loading(receiver)
    }

    pub(super) fn pick(&mut self, kind: Kind, index: usize) {
        if let Self::List(list) = self
            && let Some(choice) = list.get(index)
        {
            let label = match kind {
                Kind::Camera => choice.name.clone(),
                Kind::Screen => format!(
                    "{}: {}",
                    if choice.screen { "Display" } else { "Window" },
                    choice.name
                ),
            };
            *self = Self::preview(kind, choice.id.clone(), label);
        }
    }

    fn preview(kind: Kind, id: Option<String>, label: String) -> Self {
        let capture = match kind {
            Kind::Camera => {
                let mut config = CameraConfig::new().size(640, 480).fps(15);
                if let Some(id) = id {
                    config = config.device_id(id);
                }
                Camera::start(config)
                    .map(Capture::Camera)
                    .map_err(|e| e.message().to_owned())
            }
            Kind::Screen => {
                let target = id.map_or(ScreenTarget::SystemPicker, ScreenTarget::Source);
                ScreenCapture::start(target, ScreenCaptureConfig::new().fps(15))
                    .map(Capture::Screen)
                    .map_err(|e| e.message().to_owned())
            }
        };
        match capture {
            Ok(capture) => Self::Preview {
                capture,
                ready: false,
                label,
            },
            Err(problem) => Self::Problem(problem),
        }
    }

    pub(super) fn poll(&mut self) -> bool {
        match self {
            Self::Loading(receiver) => {
                *self = match receiver.try_recv() {
                    Ok(Ok(choices)) => Self::List(choices),
                    Ok(Err(problem)) => Self::Problem(problem),
                    Err(TryRecvError::Empty) => return false,
                    Err(TryRecvError::Disconnected) => {
                        Self::Problem("Couldn't load the list.".into())
                    }
                };
                true
            }
            Self::Preview { capture, ready, .. } => {
                if let Some(problem) = capture.problem() {
                    *self = Self::Problem(problem);
                    return true;
                }
                if !*ready && capture.surface().latest().is_some() {
                    *ready = true;
                    return true;
                }
                false
            }
            Self::Warning | Self::Problem(_) | Self::List(_) => false,
        }
    }
}
