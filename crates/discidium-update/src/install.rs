#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::sync::Arc;

use rune_update::config::UpdaterConfig;
use rune_update::engine::UpdateEngine;
use rune_update::feed::{CheckCtx, Feed, FeedOutcome, GitHubReleasesFeed};
use rune_update::model::UpdateError;
use rune_update::platform::Platform;
use rune_update::store::UpdateStore;
use rune_update::transport::{Transport, UreqTransport};
use tracing::warn;

#[cfg(target_os = "linux")]
use self::linux as system;
#[cfg(target_os = "macos")]
use self::macos as system;
#[cfg(windows)]
pub use self::system::Setup;
pub use self::system::{next_version, run_if_asked};
#[cfg(windows)]
use self::windows as system;
use crate::SLUG;
use crate::news::News;
use crate::signature::{self, GitHubBuild};

const OWNER: &str = "ominit";

struct Releases {
    feed: GitHubReleasesFeed,
    news: Arc<News>,
}

impl Feed for Releases {
    fn id(&self) -> &str {
        self.feed.id()
    }

    fn check(&self, context: &CheckCtx<'_>) -> Result<FeedOutcome, UpdateError> {
        let outcome = self.feed.check(context)?;
        if matches!(outcome, FeedOutcome::Available(_))
            && let Some(url) = self.feed.latest_download_url()
            && let Some(manifest) = context.cache.and_then(|cache| cache.get(&url))
        {
            self.news.publish(&manifest.body, context.current_version);
        }
        Ok(outcome)
    }

    fn external_artifact_url(&self, context: &CheckCtx<'_>, target: &str) -> Option<String> {
        self.feed.external_artifact_url(context, target)
    }
}

pub fn platform(
    config: UpdaterConfig,
    store: Arc<dyn UpdateStore>,
    news: Arc<News>,
) -> Option<Arc<dyn Platform>> {
    let feed = Releases {
        feed: GitHubReleasesFeed::latest_download(OWNER, SLUG),
        news,
    };
    let transport: Arc<dyn Transport> = Arc::new(UreqTransport::new());
    let signatures = GitHubBuild::new(Arc::clone(&transport))
        .inspect_err(|error| warn!(%error, "updates are off"))
        .ok()?;
    let engine = UpdateEngine::new(config, Arc::new(feed), transport, store)
        .with_signature_verifier(Arc::new(signatures))
        .with_signing_keys(signature::releases());
    system::platform(&std::env::current_exe().ok()?, Arc::new(engine))
}

#[cfg(test)]
mod tests;
