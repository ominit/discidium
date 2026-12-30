use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use tokio::sync::Notify;

use crate::VideoFrame;

const MAX_PENDING: usize = 2;
const MAX_FRAME: usize = 4 << 20;

#[derive(Default)]
pub struct Outgoing {
    state: Mutex<State>,
    changed: Notify,
}

#[derive(Default)]
struct State {
    available: bool,
    size: Option<(u32, u32)>,
    frames: VecDeque<VideoFrame>,
    stopping: bool,
}

impl Outgoing {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn available(&self, available: bool) {
        let mut state = self.lock();
        state.available = available;
        if !available {
            state.restart();
        }
    }

    pub fn is_available(&self) -> bool {
        self.lock().available
    }

    pub fn restart(&self) {
        self.lock().restart();
    }

    pub fn send(&self, frame: VideoFrame) -> bool {
        let mut state = self.lock();
        if !state.available {
            return false;
        }
        let size = (frame.width, frame.height);
        if !(1..=0x3fff).contains(&frame.width)
            || !(1..=0x3fff).contains(&frame.height)
            || frame.fps == 0
            || frame.data.len() > MAX_FRAME
            || frame.data.len() < if frame.keyframe { 10 } else { 3 }
            || frame
                .data
                .first()
                .is_none_or(|tag| (tag & 1 == 0) != frame.keyframe)
            || (!frame.keyframe && state.size != Some(size))
            || state.frames.len() >= MAX_PENDING
        {
            state.size = None;
            return false;
        }
        state.size = Some(size);
        state.frames.push_back(frame);
        drop(state);
        self.changed.notify_one();
        true
    }

    pub fn stop(&self) {
        let mut state = self.lock();
        state.restart();
        state.stopping = true;
        drop(state);
        self.changed.notify_one();
    }

    pub fn stopping(&self) -> bool {
        self.lock().stopping
    }

    pub async fn next(&self) -> Option<VideoFrame> {
        loop {
            {
                let mut state = self.lock();
                if std::mem::take(&mut state.stopping) {
                    return None;
                }
                if let Some(frame) = state.frames.pop_front() {
                    return Some(frame);
                }
            }
            self.changed.notified().await;
        }
    }
}

impl State {
    fn restart(&mut self) {
        self.frames.clear();
        self.size = None;
    }
}

#[cfg(test)]
mod tests;
