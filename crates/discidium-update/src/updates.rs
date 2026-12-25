use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use rune_update::config::UpdaterConfig;
use rune_update::hooks::UpdateHooks;
use rune_update::machine::View;
use rune_update::model::BuildChannel;
use rune_update::service::{Answer, MakePlatform, QuitDecision, Ticket, UpdaterService};
use rune_update::store::{FileUpdateStore, UpdateStore};
use rune_update::trust::{SignatureMode, TrustPolicy, WindowsPublisherPolicy};
use tracing::{info, warn};

use crate::news::News;
use crate::{APP_ID, CHANNEL, Exit, NAME, RELEASE, Status, VERSION, Wake, install};

pub struct Updates {
    service: UpdaterService,
    news: Arc<News>,
    folder: Option<PathBuf>,
    store: Arc<dyn UpdateStore>,
    asked: Option<Ticket>,
    failure: Option<Failure>,
    problem: Option<String>,
    elsewhere: bool,
}

struct Failure {
    version: Option<String>,
    reason: String,
}

pub struct Log;

impl UpdateHooks for Log {
    fn on_log(&self, is_error: bool, message: &str) {
        if is_error {
            warn!("{message}");
        } else {
            info!("{message}");
        }
    }

    fn format_error(&self, error: &str) -> String {
        error.to_owned()
    }
}

pub fn config(data_dir: &Path) -> UpdaterConfig {
    let mut config = UpdaterConfig::new(NAME, VERSION)
        .with_channels(BuildChannel::Stable, CHANNEL)
        .with_updates_dir(data_dir.join("updates"))
        .with_trust(TrustPolicy {
            signature_mode: SignatureMode::Required,
            enforce_monotonic_sequence: true,
            windows_publisher: WindowsPublisherPolicy::Disabled,
            ..TrustPolicy::default()
        });
    APP_ID.clone_into(&mut config.bundle_id);
    config.install_on_quit = true;
    config
}

impl Updates {
    pub fn start(data_dir: &Path, wake: Wake) -> Option<Self> {
        RELEASE?;
        let config = config(data_dir);
        let store: Arc<dyn UpdateStore> =
            Arc::new(FileUpdateStore::new(data_dir.join("updates.json")));
        let news = Arc::new(News::default());
        let make = {
            let (config, store, news) = (config.clone(), Arc::clone(&store), Arc::clone(&news));
            Box::new(move || install::platform(config, store, news))
        };
        Some(Self::with_platform(&config, make, store, news, wake))
    }

    fn with_platform(
        config: &UpdaterConfig,
        make: MakePlatform,
        store: Arc<dyn UpdateStore>,
        news: Arc<News>,
        wake: Wake,
    ) -> Self {
        let service = UpdaterService::start(
            config,
            make,
            Some(Arc::clone(&store)),
            Some(Arc::new(Log)),
            Some(Arc::new(|_attempt, answer| answer(QuitDecision::Approved))),
            Some(wake),
        );
        Self {
            service,
            news,
            folder: config.updates_dir.clone(),
            store,
            asked: None,
            failure: None,
            problem: None,
            elsewhere: false,
        }
    }

    pub fn status(&self) -> Status {
        let snapshot = self.service.snapshot();
        if let Some(failure) = &self.failure
            && !matches!(snapshot.state, View::Installing(_))
            && newest(&snapshot.state)
                .is_none_or(|version| failure.version.as_deref() == Some(version))
        {
            return Status::Failed(failure.reason.clone());
        }
        match &snapshot.state {
            View::DownloadRequired(version) => Status::Elsewhere {
                version: version.clone(),
                news: self.news.up_to(version),
            },
            View::Installing(version) if self.elsewhere => Status::Elsewhere {
                version: version.clone(),
                news: self.news.up_to(version),
            },
            View::Installing(_) => Status::Restarting,
            View::Ready(version) | View::Installed(version) => Status::Ready {
                version: version.clone(),
                news: self.news.up_to(version),
            },
            View::Starting
            | View::Disabled
            | View::Idle
            | View::Checking
            | View::UpToDate
            | View::Downloading(_)
            | View::Error(_) => Status::Current,
        }
    }

    pub fn next_version(&self) -> Option<Command> {
        let snapshot = self.service.snapshot();
        let View::Ready(version) = &snapshot.state else {
            return None;
        };
        install::next_version(self.folder.as_deref()?, self.store.as_ref(), version)
    }

    pub fn poll(&mut self) -> Option<Exit> {
        self.service.poll();
        if let Some(error) = self.service.take_apply_error() {
            let version = self
                .service
                .failed_apply()
                .map(|failed| failed.version.clone());
            self.fail(version, error);
        }
        if let Some(ticket) = self.asked
            && let Some(answer) = self.service.take_answer(ticket)
        {
            self.asked = None;
            if let Answer::Installed(Err(error)) = answer {
                let version = newest(&self.service.snapshot().state).map(str::to_owned);
                self.fail(version, error);
            }
        }
        let problem = if let View::Error(problem) = &self.service.snapshot().state {
            Some(problem.clone())
        } else {
            None
        };
        if problem != self.problem {
            if let Some(problem) = &problem {
                warn!(problem, "could not check for updates");
            }
            self.problem = problem;
        }
        self.service
            .take_handoff_quit()
            .then(|| match self.service.relaunches() {
                true => Exit::Relaunch,
                false => Exit::Quit,
            })
    }

    fn fail(&mut self, version: Option<String>, reason: String) {
        warn!(reason, "could not install the update");
        self.failure = Some(Failure { version, reason });
    }

    pub fn install(&mut self) {
        self.failure = None;
        if self.asked.is_none() {
            self.elsewhere = matches!(self.service.snapshot().state, View::DownloadRequired(_));
            self.asked = Some(self.service.install());
        }
    }

    pub fn focus(&mut self, focused: bool) {
        self.service.set_app_focused(focused);
    }

    pub fn quitting(&mut self) {
        self.service.quitting();
    }

    pub fn finish_quitting(&mut self) {
        self.service.finish_quit();
    }
}

fn newest(view: &View) -> Option<&str> {
    match view {
        View::Downloading(version)
        | View::Ready(version)
        | View::Installed(version)
        | View::DownloadRequired(version)
        | View::Installing(version) => Some(version),
        View::Starting
        | View::Disabled
        | View::Idle
        | View::Checking
        | View::UpToDate
        | View::Error(_) => None,
    }
}

#[cfg(test)]
mod tests;
