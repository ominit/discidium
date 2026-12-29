use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use discidium_core::net::Transport;
use tracing::debug;

use super::Images;

const DELAYS: [Duration; 3] = [
    Duration::from_secs(2),
    Duration::from_secs(8),
    Duration::from_secs(32),
];

pub(super) struct Failure {
    pub temporary: bool,
    pub wait: Option<Duration>,
}

pub(super) async fn download(
    transport: &Transport,
    address: &str,
    idle: Duration,
) -> Result<Vec<u8>, Failure> {
    let request = transport
        .image(address)
        .read_timeout(idle)
        .timeout(Duration::from_mins(2));
    let bytes = match request.send().await {
        Ok(response) if response.status().is_success() => response.bytes().await,
        Ok(response) => {
            let status = response.status();
            debug!(%status, "image download failed");
            return Err(Failure {
                temporary: matches!(status.as_u16(), 408 | 429) || status.is_server_error(),
                wait: response
                    .headers()
                    .get("retry-after")
                    .and_then(|value| value.to_str().ok()?.parse().ok())
                    .map(Duration::from_secs),
            });
        }
        Err(error) => Err(error),
    };
    bytes.map(|bytes| bytes.to_vec()).map_err(|error| {
        debug!(%error, "image download failed");
        Failure {
            temporary: !error.is_builder() && !error.is_redirect(),
            wait: None,
        }
    })
}

#[derive(Default)]
struct Failed {
    times: usize,
    due: Option<Instant>,
}

pub(super) struct Retries {
    pub sender: Sender<(String, Failure)>,
    receiver: Receiver<(String, Failure)>,
    failed: BTreeMap<String, Failed>,
}

impl Retries {
    pub fn new() -> Self {
        let (sender, receiver) = channel();
        Self {
            sender,
            receiver,
            failed: BTreeMap::new(),
        }
    }

    pub fn succeeded(&mut self, url: &str) {
        self.failed.remove(url);
    }

    fn note(&mut self, url: String, failure: &Failure, now: Instant) {
        if !failure.temporary {
            self.failed.remove(&url);
            return;
        }
        let failed = self.failed.entry(url).or_default();
        let delay = DELAYS.get(failed.times).copied().unwrap_or_default();
        failed.times += 1;
        failed.due = now.checked_add(delay.max(failure.wait.unwrap_or_default()));
    }

    fn waiting(&mut self) -> impl Iterator<Item = (&String, &mut Option<Instant>)> {
        self.failed
            .iter_mut()
            .filter(|(_, failed)| failed.times <= DELAYS.len())
            .map(|(url, failed)| (url, &mut failed.due))
    }
}

impl Images {
    pub fn release_failed(&mut self, now: Instant) -> bool {
        while let Ok((url, failure)) = self.retries.receiver.try_recv() {
            self.retries.note(url, &failure, now);
        }
        let mut released = false;
        for (url, due) in self.retries.waiting() {
            if due.take_if(|due| *due <= now).is_some() {
                self.requested.remove(url);
                released = true;
            }
        }
        released
    }

    pub fn next_release(&mut self, now: Instant) -> Option<Duration> {
        let due = self.retries.waiting().filter_map(|(_, due)| *due).min()?;
        Some(due.saturating_duration_since(now))
    }

    pub fn reconnected(&mut self) {
        for failed in self.retries.failed.values_mut() {
            failed.times = 0;
        }
    }

    #[cfg(test)]
    pub fn fail_at(&mut self, url: &str, at: Instant) {
        let failure = Failure {
            temporary: true,
            wait: None,
        };
        self.retries.note(url.to_owned(), &failure, at);
    }
}

#[cfg(test)]
mod tests;
