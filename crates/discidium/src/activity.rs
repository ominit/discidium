#[cfg(target_os = "linux")]
mod wayland;

use std::sync::{Arc, Mutex, OnceLock, PoisonError, mpsc};
use std::time::{Duration, Instant};

use crate::state::Wake;

#[derive(Default)]
pub struct Activity {
    source: OnceLock<Source>,
    wake: Option<Wake>,
}

enum Source {
    #[cfg(target_os = "linux")]
    Wayland(Arc<Mutex<Option<Instant>>>),
    Polled {
        request: mpsc::SyncSender<()>,
        sample: Arc<Mutex<Sample>>,
    },
    Unavailable,
}

#[derive(Default)]
struct Sample {
    measured: Option<Instant>,
    quiet: Duration,
    pending: bool,
}

impl Activity {
    pub fn system(wake: Wake) -> Self {
        Self {
            source: OnceLock::new(),
            wake: Some(wake),
        }
    }

    pub fn idle_for(&self, now: Instant) -> Duration {
        let source = self.source.get_or_init(|| match &self.wake {
            Some(wake) => Source::system(Arc::clone(wake)),
            None => Source::Unavailable,
        });
        match source {
            #[cfg(target_os = "linux")]
            Source::Wayland(since) => since
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .map_or(Duration::ZERO, |at| now.saturating_duration_since(at)),
            Source::Polled { request, sample } => {
                let mut sample = sample.lock().unwrap_or_else(PoisonError::into_inner);
                let age = sample
                    .measured
                    .map_or(Duration::MAX, |at| now.saturating_duration_since(at));
                if age >= Duration::from_secs(1) && !sample.pending {
                    sample.pending = request.try_send(()).is_ok();
                }
                let quiet = sample.quiet;
                drop(sample);
                if age > Duration::from_secs(30) {
                    return Duration::ZERO;
                }
                quiet
            }
            Source::Unavailable => Duration::ZERO,
        }
    }
}

impl Source {
    fn system(wake: Wake) -> Self {
        #[cfg(target_os = "linux")]
        if std::env::var_os("WAYLAND_DISPLAY").is_some()
            || std::env::var_os("WAYLAND_SOCKET").is_some()
            || std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland")
        {
            let since = Arc::new(Mutex::new(None));
            if wayland::watch(Arc::clone(&since), Arc::clone(&wake)) {
                return Self::Wayland(since);
            }
            return Self::poll(wayland::mutter_idle, wake);
        }
        Self::poll(idle_time, wake)
    }

    fn poll(read: impl Fn() -> Option<Duration> + Send + 'static, wake: Wake) -> Self {
        let (request, requests) = mpsc::sync_channel(1);
        let sample = Arc::new(Mutex::new(Sample::default()));
        let output = Arc::clone(&sample);
        let worker = std::thread::Builder::new()
            .name("idle-time".to_owned())
            .spawn(move || {
                while requests.recv().is_ok() {
                    let quiet = read().unwrap_or_default();
                    let mut previous = output.lock().unwrap_or_else(PoisonError::into_inner);
                    let notify = previous.quiet.max(quiet) >= Duration::from_secs(30);
                    *previous = Sample {
                        measured: Some(Instant::now()),
                        quiet,
                        pending: false,
                    };
                    drop(previous);
                    if notify {
                        wake();
                    }
                }
            });
        if worker.is_err() {
            return Self::Unavailable;
        }
        Self::Polled { request, sample }
    }
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn idle_time() -> Option<Duration> {
    system_idle_time::get_idle_time().ok()
}

#[cfg(target_os = "macos")]
fn idle_time() -> Option<Duration> {
    use objc2_core_graphics::{CGEventSource, CGEventSourceStateID, CGEventType};

    const ANY_INPUT: CGEventType = CGEventType(u32::MAX);
    let seconds = CGEventSource::seconds_since_last_event_type(
        CGEventSourceStateID::CombinedSessionState,
        ANY_INPUT,
    );
    Duration::try_from_secs_f64(seconds).ok()
}

#[cfg(test)]
mod tests;
