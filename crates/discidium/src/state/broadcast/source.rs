use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use rune::{
    Camera, CameraConfig, MediaPermission, NativeSurface, Pixels, ScreenCapture,
    ScreenCaptureConfig, ScreenListOptions, ScreenPickerKind, ScreenSource, ScreenTarget,
};

use super::{Kind, Limits};
use crate::state::Wake;

pub struct Choice {
    pub name: String,
    pub screen: bool,
    pub detail: Option<String>,
    pub(super) window: Option<(u32, String)>,
    id: Option<String>,
    thumbnail: Thumbnail,
}

enum Thumbnail {
    Unrequested,
    Loading(Receiver<Option<Pixels>>),
    Done(Option<Pixels>),
}

impl Choice {
    fn camera(name: String, id: Option<String>) -> Self {
        Self {
            name,
            id,
            screen: false,
            detail: None,
            window: None,
            thumbnail: Thumbnail::Done(None),
        }
    }

    pub(super) fn load_thumbnail(&mut self, wake: Wake) {
        if let Some(id) = &self.id
            && matches!(self.thumbnail, Thumbnail::Unrequested)
        {
            let (sender, receiver) = channel();
            self.thumbnail = Thumbnail::Loading(receiver);
            ScreenSource::thumbnail(id, 368, move |pixels| {
                if sender.send(pixels).is_ok() {
                    wake();
                }
            });
        }
    }

    pub fn thumbnail(&self) -> Option<&Pixels> {
        match &self.thumbnail {
            Thumbnail::Done(image) => image.as_ref(),
            Thumbnail::Loading(_) | Thumbnail::Unrequested => None,
        }
    }

    fn poll(&mut self) -> bool {
        let Thumbnail::Loading(receiver) = &self.thumbnail else {
            return false;
        };
        let pixels = match receiver.try_recv() {
            Ok(pixels) => pixels,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => None,
        };
        let loaded = pixels.is_some();
        self.thumbnail = Thumbnail::Done(pixels);
        loaded
    }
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

#[derive(Clone)]
pub struct Preview {
    pub capture: Rc<Capture>,
    pub size: Option<[u32; 2]>,
    pub source: Option<rune::ScreenSourceKind>,
    pub label: String,
}

impl Preview {
    pub(super) fn refresh_size(&mut self) -> bool {
        let current = self
            .capture
            .surface()
            .latest_transfer_and_display_size()
            .map(|(_, size)| size)
            .filter(|[w, h]| *w > 0 && *h > 0);
        std::mem::replace(&mut self.size, current) != current
    }

    pub(super) fn change_cursor(&mut self, visible: bool) -> Result<(), String> {
        let Capture::Screen(screen) = self.capture.as_ref() else {
            return Ok(());
        };
        let config = screen.config().clone().show_cursor(visible);
        let replacement = ScreenCapture::start(screen.target().clone(), config)
            .map_err(|error| error.message().to_owned())?;
        self.capture = Rc::new(Capture::Screen(replacement));
        self.size = None;
        Ok(())
    }
}

pub enum Picker {
    Warning,
    Loading(Receiver<Choices>),
    List(Vec<Choice>),
    Preview(Preview),
    Problem(String),
}

impl Picker {
    pub(super) fn open(kind: Kind, limits: Limits, cursor: bool, wake: Wake) -> Self {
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
                        .map(|device| Choice::camera(device.name, Some(device.id)))
                        .collect();
                    if choices.is_empty() {
                        choices.push(Choice::camera("Default camera".to_owned(), None));
                    }
                    send(Ok(choices));
                });
            }),
            Kind::Screen if ScreenCapture::picker_kind() == ScreenPickerKind::SystemOwned => {
                return Self::preview(
                    kind,
                    limits,
                    cursor,
                    None,
                    "Screen or window selected by your desktop".into(),
                    None,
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
                        .map(|source| {
                            let [w, h] = source.size_px;
                            let window = source
                                .window_number
                                .filter(|_| source.kind == rune::ScreenSourceKind::Window)
                                .map(|number| {
                                    (
                                        number,
                                        source
                                            .app_name
                                            .clone()
                                            .unwrap_or_else(|| source.title.clone()),
                                    )
                                });
                            let detail = source
                                .app_name
                                .filter(|app| *app != source.title)
                                .or_else(|| (w > 0 && h > 0).then(|| format!("{w} × {h}")));
                            Choice {
                                name: source.title,
                                screen: source.kind == rune::ScreenSourceKind::Display,
                                detail,
                                window,
                                id: Some(source.id),
                                thumbnail: Thumbnail::Unrequested,
                            }
                        })
                        .collect()));
                });
            }),
        }
        Self::Loading(receiver)
    }

    pub(super) fn pick(&mut self, kind: Kind, limits: Limits, cursor: bool, index: usize) {
        if let Self::List(list) = self
            && let Some(choice) = list.get(index)
        {
            let source = (kind == Kind::Screen).then_some(if choice.screen {
                rune::ScreenSourceKind::Display
            } else {
                rune::ScreenSourceKind::Window
            });
            *self = Self::preview(
                kind,
                limits,
                cursor,
                choice.id.clone(),
                choice.name.clone(),
                source,
            );
        }
    }

    fn preview(
        kind: Kind,
        limits: Limits,
        cursor: bool,
        id: Option<String>,
        label: String,
        source: Option<rune::ScreenSourceKind>,
    ) -> Self {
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
                ScreenCapture::start(
                    target,
                    ScreenCaptureConfig::new()
                        .fps(limits.max_fps())
                        .show_cursor(cursor),
                )
                .map(Capture::Screen)
                .map_err(|e| e.message().to_owned())
            }
        };
        match capture {
            Ok(capture) => Self::Preview(Preview {
                capture: Rc::new(capture),
                size: None,
                source,
                label,
            }),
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
            Self::Preview(preview) => {
                if let Some(problem) = preview.capture.problem() {
                    *self = Self::Problem(problem);
                    return true;
                }
                preview.refresh_size()
            }
            Self::List(list) => {
                let mut changed = false;
                for choice in list {
                    changed |= choice.poll();
                }
                changed
            }
            Self::Warning | Self::Problem(_) => false,
        }
    }
}
