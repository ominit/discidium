use std::cell::Cell;
use std::path::PathBuf;

use rune::{App, Cx, OffscreenPlacement, WindowPlacement};
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::State;

pub const MIN_SIZE: (f32, f32) = (720.0, 480.0);
pub const DEFAULT_SIZE: (f32, f32) = (1200.0, 760.0);

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Frame {
    Positioned {
        position: (i32, i32),
        size: (u32, u32),
        scale: f64,
    },
    Logical((f32, f32)),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Saved {
    normal: Option<Frame>,
    maximized: bool,
}

impl Saved {
    fn observe(&mut self, placement: WindowPlacement) {
        if placement.full_screen || placement.minimized {
            return;
        }
        let frame = if placement.maximized {
            placement.restore
        } else {
            Some((placement.position, placement.content_size))
        };
        if let Some((position, size)) = frame {
            let scale = placement.scale;
            if size.0 == 0 || size.1 == 0 || !scale.is_finite() || scale <= 0.0 {
                return;
            }
            self.normal = Some(Frame::Positioned {
                position,
                size,
                scale,
            });
        }
        self.maximized = placement.maximized;
    }

    fn positioned(self) -> Option<WindowPlacement> {
        let Frame::Positioned {
            position,
            size,
            scale,
        } = self.normal?
        else {
            return None;
        };
        let placement = WindowPlacement {
            position,
            content_size: size,
            scale,
            maximized: self.maximized,
            ..WindowPlacement::default()
        };
        let (width, height) = placement.logical_content_size();
        (scale > 0.0
            && scale.is_finite()
            && width > 0.0
            && height > 0.0
            && width.is_finite()
            && height.is_finite())
        .then_some(placement)
    }
}

#[derive(Default)]
pub struct Placement {
    file: Option<PathBuf>,
    saved: Saved,
    unpositioned: Cell<Option<Saved>>,
}

impl Placement {
    pub fn load(file: Option<PathBuf>) -> Self {
        let saved = file
            .as_ref()
            .and_then(|file| std::fs::read(file).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            file,
            saved,
            unpositioned: Cell::new(Some(saved)),
        }
    }

    pub fn size(&self) -> (f32, f32) {
        let (width, height) = match self.saved.normal {
            Some(Frame::Logical(size)) => size,
            _ => self
                .saved
                .positioned()
                .map_or(DEFAULT_SIZE, |frame| frame.logical_content_size()),
        };
        if !width.is_finite() || !height.is_finite() {
            return DEFAULT_SIZE;
        }
        (width.max(MIN_SIZE.0), height.max(MIN_SIZE.1))
    }

    pub fn restore(&self, app: App<State>) -> App<State> {
        let app = app.on_placement(|state, placement, _| {
            state.placement.observe(placement);
            false
        });
        match self.saved.positioned() {
            Some(mut placement) => {
                let (width, height) = placement.logical_content_size();
                if width < MIN_SIZE.0 || height < MIN_SIZE.1 {
                    placement.content_size = (0, 0);
                }
                app.window_placement(placement)
                    .offscreen_placement(OffscreenPlacement::ClampToNearest)
            }
            None => app.maximized(self.saved.maximized),
        }
    }

    fn observe(&mut self, placement: WindowPlacement) {
        self.unpositioned.set(None);
        self.saved.observe(placement);
    }

    pub fn view(&self, cx: &Cx<State>) {
        let Some(mut saved) = self.unpositioned.get() else {
            return;
        };
        if cx.is_full_screen() {
            return;
        }
        saved.maximized = cx.is_maximized();
        if !saved.maximized {
            let size = cx.window_size();
            if size.0 <= 0.0 || size.1 <= 0.0 {
                return;
            }
            saved.normal = Some(Frame::Logical(size));
        }
        self.unpositioned.set(Some(saved));
    }

    pub fn save(&self) {
        let Some(file) = &self.file else {
            return;
        };
        let saved = self.unpositioned.get().unwrap_or(self.saved);
        let written = serde_json::to_vec(&saved)
            .map_err(std::io::Error::other)
            .and_then(|bytes| crate::private_file::write(file, bytes));
        if let Err(error) = written {
            warn!(%error, "could not save the window placement");
        }
    }
}

#[cfg(test)]
mod tests;
